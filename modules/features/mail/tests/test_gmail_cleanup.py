"""Tests unitaires du squelette gmail-cleanup.

Lancement : `python3 -m unittest discover tests` depuis le dossier du module,
ou via le check Nix `gmail-cleanup`.
"""

import contextlib
import email
import io
import json
import os
import signal
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))

import gmail_cleanup
from gmail_cleanup import (
    DEFAULT_WHITELIST,
    SCHEMA_VERSION,
    Config,
    ConfigError,
    FileLock,
    LockError,
    StateError,
    StopRequested,
    analyze_message,
    bodystructure,
    connect,
    detect_host,
    extract_body,
    get_meta,
    load_config,
    load_whitelist,
    migrate,
    open_db,
    parse_args,
    request_stop,
    reset_signal_handlers,
    run,
    select_text_part,
    set_meta,
    strip_html,
)

FIXTURES = Path(__file__).resolve().parent / "fixtures"

EXPECTED_MESSAGE_COLUMNS = {
    "msgid",
    "threadid",
    "uid",
    "uidvalidity",
    "internaldate",
    "from_addr",
    "from_name",
    "subject",
    "size",
    "labels",
    "has_pdf",
    "protected",
    "protected_by",
    "decision",
    "conf_a",
    "conf_b",
    "model_a",
    "model_b",
    "raw_a",
    "raw_b",
    "category",
    "reason",
    "action",
    "action_at",
    "purged_at",
    "rescued",
    "first_seen",
    "last_checked",
}


def make_config(**overrides) -> Config:
    values = {
        "host": "hyper",
        "account": "test@example.fr",
        "state_dir": Path("/tmp/gmail-cleanup-test"),
        "secret_path": Path("/tmp/gmail-cleanup-test/secret"),
        "whitelist_dir": Path("/tmp/gmail-cleanup-test/whitelist.d"),
        "nix_whitelist_path": Path("/tmp/gmail-cleanup-test/whitelist.json"),
        "archive_dir": Path("/tmp/gmail-cleanup-test/archive"),
        "ollama_url": "http://127.0.0.1:11434",
        "models": ("modele-a", "modele-b"),
        "label": "Test/Quarantine",
        "confidence": 90,
        "min_age_days": 365,
        "purge_delay_days": 7,
        "protect_pdf": True,
        "limits": {"scan": 0, "classify": 10, "apply": 0, "purge": 10},
        "can_mutate": True,
    }
    values.update(overrides)
    return Config(**values)


class ParserTest(unittest.TestCase):
    def test_all_phases_parse(self):
        commands = {
            "scan": [],
            "classify": [],
            "apply": [],
            "purge": [],
            "status": [],
            "sample": [],
            "eval": [],
            "rescue": ["--query", "older_than:1y"],
        }
        for command, extra in commands.items():
            with self.subTest(command=command):
                args = parse_args([command, *extra])
                self.assertEqual(args.command, command)

    def test_whitelist_subcommands_parse(self):
        self.assertEqual(parse_args(["whitelist", "list"]).whitelist_command, "list")
        self.assertEqual(
            parse_args(["whitelist", "add", "--domain", "example.fr"]).domain, "example.fr"
        )
        self.assertEqual(parse_args(["whitelist", "add", "--sender", "a@b.fr"]).sender, "a@b.fr")
        self.assertEqual(parse_args(["whitelist", "add", "--regex", "facture"]).regex, "facture")
        self.assertEqual(parse_args(["whitelist", "test", "x.eml"]).file, "x.eml")

    def test_whitelist_add_requires_exactly_one_kind(self):
        with self.assertRaises(SystemExit):
            parse_args(["whitelist", "add"])
        with self.assertRaises(SystemExit):
            parse_args(["whitelist", "add", "--domain", "a.fr", "--sender", "b@c.fr"])

    def test_missing_command_rejected(self):
        with self.assertRaises(SystemExit):
            parse_args([])

    def test_defaults(self):
        args = parse_args(["status"])
        self.assertFalse(args.dry_run)
        self.assertIsNone(args.limit)
        self.assertIsNone(args.purge_delay)
        self.assertIsNone(args.force_msgid)
        self.assertIsNone(args.host)
        self.assertIsNone(args.state_dir)

    def test_global_flags_before_or_after_command(self):
        flags = ["--dry-run", "--limit", "5", "--purge-delay", "0", "--force-msgid", "42"]
        for argv in ([*flags, "scan"], ["scan", *flags]):
            with self.subTest(argv=argv):
                args = parse_args(argv)
                self.assertTrue(args.dry_run)
                self.assertEqual(args.limit, 5)
                self.assertEqual(args.purge_delay, 0)
                self.assertEqual(args.force_msgid, "42")


class ConfigTest(unittest.TestCase):
    def test_hyper_profile(self):
        cfg = load_config(parse_args(["--host", "hyper", "status"]), env={})
        self.assertEqual(cfg.host, "hyper")
        self.assertEqual(cfg.state_dir, Path("/var/lib/gmail-cleanup"))
        self.assertEqual(cfg.models, ("qwen3:8b", "gemma3:4b"))
        self.assertTrue(cfg.can_mutate)
        self.assertEqual(cfg.limit_for("classify"), 1000)
        self.assertEqual(cfg.limit_for("purge"), 200)
        self.assertEqual(cfg.purge_delay_days, 7)
        self.assertEqual(cfg.confidence, 90)

    def test_m4_profile_is_readonly(self):
        cfg = load_config(parse_args(["--host", "m4", "status"]), env={})
        self.assertFalse(cfg.can_mutate)
        self.assertEqual(cfg.ollama_url, "http://100.76.159.66:11434")
        self.assertEqual(cfg.models, ("qwen3:14b", "gemma3:4b"))
        self.assertTrue(str(cfg.state_dir).endswith(".local/state/gmail-cleanup"))

    def test_detect_host(self):
        self.assertEqual(detect_host(env={}, platform="darwin"), "m4")
        self.assertEqual(detect_host(env={}, platform="linux"), "hyper")
        self.assertEqual(
            detect_host(env={"GMAIL_CLEANUP_HOST": "hyper"}, platform="darwin"), "hyper"
        )

    def test_unknown_host_rejected(self):
        with self.assertRaises(ConfigError):
            load_config(parse_args(["--host", "nope", "status"]), env={})

    def test_env_overrides(self):
        env = {
            "GMAIL_CLEANUP_ACCOUNT": "autre@example.fr",
            "GMAIL_CLEANUP_STATE_DIR": "/tmp/gc-state",
            "GMAIL_CLEANUP_MODELS": "m1, m2",
            "GMAIL_CLEANUP_CONFIDENCE": "80",
            "GMAIL_CLEANUP_PURGE_DELAY_DAYS": "3",
            "GMAIL_CLEANUP_CLASSIFY_LIMIT": "12",
        }
        cfg = load_config(parse_args(["--host", "hyper", "status"]), env=env)
        self.assertEqual(cfg.account, "autre@example.fr")
        self.assertEqual(cfg.state_dir, Path("/tmp/gc-state"))
        self.assertEqual(cfg.models, ("m1", "m2"))
        self.assertEqual(cfg.confidence, 80)
        self.assertEqual(cfg.purge_delay_days, 3)
        self.assertEqual(cfg.limit_for("classify"), 12)

    def test_invalid_env_int_rejected(self):
        with self.assertRaises(ConfigError):
            load_config(parse_args(["status"]), env={"GMAIL_CLEANUP_CONFIDENCE": "abc"})

    def test_cli_limit_overrides_profile(self):
        cfg = load_config(parse_args(["--host", "hyper", "classify", "--limit", "7"]), env={})
        self.assertEqual(cfg.limit_for("classify"), 7)

    def test_cli_purge_delay_overrides_profile(self):
        cfg = load_config(parse_args(["--host", "hyper", "purge", "--purge-delay", "0"]), env={})
        self.assertEqual(cfg.purge_delay_days, 0)

    def test_cli_state_dir_overrides_env(self):
        cfg = load_config(
            parse_args(["--host", "hyper", "status", "--state-dir", "/tmp/x"]),
            env={"GMAIL_CLEANUP_STATE_DIR": "/tmp/y"},
        )
        self.assertEqual(cfg.state_dir, Path("/tmp/x"))

    def test_limit_rejected_on_status(self):
        with self.assertRaises(ConfigError):
            load_config(parse_args(["status", "--limit", "3"]), env={})

    def test_whitelist_paths_per_host(self):
        hyper = load_config(parse_args(["--host", "hyper", "status"]), env={})
        self.assertEqual(hyper.nix_whitelist_path, Path("/etc/gmail-cleanup/whitelist.json"))
        self.assertTrue(hyper.protect_pdf)
        m4 = load_config(parse_args(["--host", "m4", "status"]), env={})
        self.assertTrue(
            str(m4.nix_whitelist_path).endswith(".config/gmail-cleanup/whitelist.json")
        )

    def test_protect_pdf_env_override(self):
        cfg = load_config(
            parse_args(["--host", "hyper", "status"]),
            env={"GMAIL_CLEANUP_PROTECT_PDF": "non"},
        )
        self.assertFalse(cfg.protect_pdf)
        with self.assertRaises(ConfigError):
            load_config(
                parse_args(["--host", "hyper", "status"]),
                env={"GMAIL_CLEANUP_PROTECT_PDF": "peut-être"},
            )


class WhitelistTest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = Path(self.tmp.name)

    def config(self, **overrides) -> Config:
        return make_config(
            state_dir=self.root / "state",
            whitelist_dir=self.root / "whitelist.d",
            nix_whitelist_path=self.root / "whitelist.json",
            **overrides,
        )

    def test_embedded_defaults_protect_administrative_mail(self):
        whitelist = load_whitelist(self.config())
        self.assertGreaterEqual(
            len(whitelist.entries), len(DEFAULT_WHITELIST["domains"])
        )
        for address in (
            "service@impots.gouv.fr",
            "x@mail.impots.gouv.fr",
            "a@b.gouv.fr",
            "secretariat@ac-paris.fr",
        ):
            with self.subTest(address=address):
                match = whitelist.evaluate(from_addr=address, subject="Dossier")
                self.assertIsNotNone(match)
                self.assertEqual(match.layer, "defaults")
                self.assertEqual(match.kind, "domain")
        match = whitelist.evaluate(from_name="Mairie de Trifouillis", subject="Acte civil")
        self.assertIsNotNone(match)
        self.assertEqual(match.kind, "regex")

    def test_defaults_do_not_protect_benign_mail(self):
        whitelist = load_whitelist(self.config())
        self.assertIsNone(
            whitelist.evaluate(
                from_addr="promo@example.com", from_name="Promo", subject="Soldes"
            )
        )

    def test_nix_layer(self):
        (self.root / "whitelist.json").write_text(
            json.dumps(
                {
                    "domains": ["assurance.com"],
                    "senders": ["notaire@etude.fr"],
                    "patterns": ["bail|acte"],
                }
            ),
            encoding="utf-8",
        )
        whitelist = load_whitelist(self.config())
        match = whitelist.evaluate(from_addr="contact@assurance.com")
        self.assertEqual((match.layer, match.kind), ("nix", "domain"))
        match = whitelist.evaluate(from_addr="notaire@etude.fr")
        self.assertEqual((match.layer, match.kind), ("nix", "sender"))
        match = whitelist.evaluate(from_addr="autre@example.fr", subject="Votre acte notarié")
        self.assertEqual((match.layer, match.kind), ("nix", "regex"))

    def test_first_match_wins_layer_order(self):
        (self.root / "whitelist.json").write_text(
            json.dumps({"senders": ["x@impots.gouv.fr"]}), encoding="utf-8"
        )
        directory = self.root / "whitelist.d"
        directory.mkdir()
        (directory / "local.txt").write_text(
            "sender:x@impots.gouv.fr\n", encoding="utf-8"
        )
        match = load_whitelist(self.config()).evaluate(from_addr="x@impots.gouv.fr")
        self.assertEqual(match.layer, "defaults")

    def test_overlay_layer_and_ignored_lines(self):
        directory = self.root / "whitelist.d"
        directory.mkdir()
        (directory / "local.txt").write_text(
            "# commentaire\n"
            "\n"
            "pasdeprefixe\n"
            "domain:avocat.fr\n"
            "sender:greffe@tribunal.fr\n"
            "regex:jugement|audience\n",
            encoding="utf-8",
        )
        whitelist = load_whitelist(self.config())
        match = whitelist.evaluate(from_addr="cabinet@avocat.fr")
        self.assertEqual((match.layer, match.kind), ("overlay", "domain"))
        match = whitelist.evaluate(from_addr="greffe@tribunal.fr")
        self.assertEqual((match.layer, match.kind), ("overlay", "sender"))
        match = whitelist.evaluate(from_addr="a@example.fr", subject="Votre audience")
        self.assertEqual((match.layer, match.kind), ("overlay", "regex"))

    def test_pdf_layer_is_last_and_optional(self):
        match = load_whitelist(self.config()).evaluate(
            from_addr="promo@example.com", has_pdf=True
        )
        self.assertEqual((match.layer, match.kind), ("pdf", "pdf"))
        self.assertIsNone(
            load_whitelist(self.config(protect_pdf=False)).evaluate(
                from_addr="promo@example.com", has_pdf=True
            )
        )

    def test_invalid_nix_json_rejected(self):
        (self.root / "whitelist.json").write_text("{", encoding="utf-8")
        with self.assertRaises(ConfigError):
            load_whitelist(self.config())

    def test_invalid_regex_rejected(self):
        directory = self.root / "whitelist.d"
        directory.mkdir()
        (directory / "local.txt").write_text("regex:([\n", encoding="utf-8")
        with self.assertRaises(ConfigError):
            load_whitelist(self.config())


class MimeTest(unittest.TestCase):
    def facts(self, name: str):
        return analyze_message((FIXTURES / name).read_bytes())

    def test_pdf_in_part_one_still_finds_text(self):
        facts = self.facts("pdf_part1.eml")
        self.assertIn("Texte de la partie deux à conserver.", facts.body)
        self.assertTrue(facts.has_pdf)

    def test_bodystructure_paths_follow_mime_order(self):
        msg = email.message_from_bytes((FIXTURES / "pdf_part1.eml").read_bytes())
        parts = bodystructure(msg)
        self.assertEqual([p.path for p in parts], [(1,), (2,)])
        self.assertEqual(parts[0].content_type, "application/pdf")
        self.assertEqual(select_text_part(parts).path, (2,))

    def test_iso8859_quoted_printable(self):
        facts = self.facts("iso8859_qp.eml")
        self.assertIn("Déclaration d'impôts à déposer", facts.body)
        self.assertEqual(facts.from_name, "Trésor Public")
        self.assertEqual(facts.subject, "Déclaration d'impôts")

    def test_base64_html_is_stripped(self):
        facts = self.facts("html_base64.eml")
        self.assertIn("Bonjour", facts.body)
        self.assertIn("tous !", facts.body)
        self.assertNotIn("<", facts.body)
        self.assertNotIn("var x", facts.body)
        self.assertEqual(facts.subject, "Les affaires du jour")

    def test_nested_rfc822_body(self):
        facts = self.facts("nested_rfc822.eml")
        self.assertIn("Contenu imbriqué transmis.", facts.body)
        self.assertFalse(facts.has_pdf)

    def test_nested_rfc822_parts_are_reachable(self):
        msg = email.message_from_bytes((FIXTURES / "nested_rfc822.eml").read_bytes())
        parts = bodystructure(msg)
        self.assertEqual([p.path for p in parts], [(1,)])
        self.assertEqual(parts[0].content_type, "text/plain")

    def test_message_without_text_part(self):
        facts = self.facts("no_text.eml")
        self.assertEqual(facts.body, "")
        self.assertTrue(facts.has_pdf)

    def test_plain_preferred_over_html(self):
        msg = email.message_from_bytes((FIXTURES / "alternative.eml").read_bytes())
        self.assertEqual(extract_body(msg).strip(), "Version texte brut.")

    def test_attachment_text_part_is_not_body(self):
        raw = (
            b"From: a@example.fr\nMIME-Version: 1.0\n"
            b"Content-Type: multipart/mixed; boundary=B\n\n"
            b"--B\nContent-Type: text/plain; charset=utf-8\n\nCorps\n"
            b"--B\nContent-Type: text/plain; charset=utf-8\n"
            b"Content-Disposition: attachment; filename=n.txt\n\nPiece jointe\n--B--\n"
        )
        self.assertEqual(analyze_message(raw).body.strip(), "Corps")

    def test_strip_html(self):
        self.assertEqual(strip_html("<p>Bonjour <b>toi</b></p>"), "Bonjour toi")


class StateTest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.db = Path(self.tmp.name) / "state.db"

    def test_fresh_schema_and_version(self):
        conn = connect(self.db)
        self.addCleanup(conn.close)
        self.assertEqual(migrate(conn), SCHEMA_VERSION)
        tables = {
            row[0] for row in conn.execute("SELECT name FROM sqlite_master WHERE type = 'table'")
        }
        self.assertLessEqual({"messages", "sent_threads", "meta"}, tables)

    def test_migrate_is_idempotent(self):
        conn = connect(self.db)
        self.addCleanup(conn.close)
        migrate(conn)
        self.assertEqual(migrate(conn), SCHEMA_VERSION)

    def test_messages_columns(self):
        conn = connect(self.db)
        self.addCleanup(conn.close)
        migrate(conn)
        columns = {row[1] for row in conn.execute("PRAGMA table_info(messages)")}
        self.assertLessEqual(EXPECTED_MESSAGE_COLUMNS, columns)

    def test_future_version_refused(self):
        conn = connect(self.db)
        self.addCleanup(conn.close)
        migrate(conn)
        conn.execute(f"PRAGMA user_version = {SCHEMA_VERSION + 1}")
        with self.assertRaises(StateError):
            migrate(conn)

    def test_meta_roundtrip(self):
        conn = connect(self.db)
        self.addCleanup(conn.close)
        migrate(conn)
        self.assertIsNone(get_meta(conn, "missing"))
        set_meta(conn, "last_scan", 123)
        self.assertEqual(get_meta(conn, "last_scan"), "123")
        set_meta(conn, "last_scan", 456)
        self.assertEqual(get_meta(conn, "last_scan"), "456")

    def test_connect_creates_parent_dir(self):
        nested = Path(self.tmp.name) / "a" / "b" / "state.db"
        conn = connect(nested)
        self.addCleanup(conn.close)
        self.assertTrue(nested.parent.is_dir())

    def test_open_db_migrates(self):
        cfg = make_config(state_dir=Path(self.tmp.name))
        conn = open_db(cfg)
        self.addCleanup(conn.close)
        version = conn.execute("PRAGMA user_version").fetchone()[0]
        self.assertEqual(version, SCHEMA_VERSION)


class LockTest(unittest.TestCase):
    def test_lock_is_exclusive_and_released(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "state.lock"
            with FileLock(path):
                self.assertTrue(path.exists())
                with self.assertRaises(LockError):
                    with FileLock(path):
                        pass
            with FileLock(path):
                pass


class SignalTest(unittest.TestCase):
    def setUp(self):
        self.saved = {
            signal.SIGINT: signal.getsignal(signal.SIGINT),
            signal.SIGTERM: signal.getsignal(signal.SIGTERM),
        }
        self.addCleanup(self._restore)

    def _restore(self):
        for signum, handler in self.saved.items():
            signal.signal(signum, handler)

    def test_request_stop_raises(self):
        with self.assertRaises(StopRequested):
            request_stop(signal.SIGTERM, None)

    def test_install_and_reset(self):
        gmail_cleanup.install_signal_handlers()
        self.assertIs(signal.getsignal(signal.SIGINT), request_stop)
        self.assertIs(signal.getsignal(signal.SIGTERM), request_stop)
        reset_signal_handlers()
        self.assertIs(signal.getsignal(signal.SIGTERM), signal.SIG_DFL)


class RunTest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.env = mock.patch.dict(
            os.environ,
            {
                "GMAIL_CLEANUP_STATE_DIR": self.tmp.name,
                "GMAIL_CLEANUP_HOST": "hyper",
                "GMAIL_CLEANUP_WHITELIST_DIR": str(Path(self.tmp.name) / "whitelist.d"),
                "GMAIL_CLEANUP_NIX_WHITELIST": str(Path(self.tmp.name) / "whitelist.json"),
            },
        )
        self.env.start()
        self.addCleanup(self.env.stop)
        self.saved = {
            signal.SIGINT: signal.getsignal(signal.SIGINT),
            signal.SIGTERM: signal.getsignal(signal.SIGTERM),
        }
        self.addCleanup(self._restore_signals)

    def _restore_signals(self):
        for signum, handler in self.saved.items():
            signal.signal(signum, handler)

    def _run(self, argv):
        out, err = io.StringIO(), io.StringIO()
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            code = run(argv)
        return code, out.getvalue(), err.getvalue()

    def test_status_without_db(self):
        code, out, _ = self._run(["status"])
        self.assertEqual(code, 0)
        self.assertIn("absente", out)

    def test_phase_stubs_return_zero(self):
        for command in ("scan", "classify", "apply", "purge"):
            with self.subTest(command=command):
                code, out, _ = self._run([command, "--dry-run"])
                self.assertEqual(code, 0)
                self.assertIn(f"phase {command}", out)

    def test_scan_creates_state_and_releases_lock(self):
        code, _, _ = self._run(["scan", "--dry-run"])
        self.assertEqual(code, 0)
        self.assertTrue((Path(self.tmp.name) / "state.db").exists())
        with FileLock(Path(self.tmp.name) / "state.lock"):
            pass

    def test_status_after_scan_reads_state(self):
        self._run(["scan", "--dry-run"])
        code, out, _ = self._run(["status"])
        self.assertEqual(code, 0)
        self.assertIn("messages", out)

    def test_apply_refused_on_readonly_host(self):
        os.environ["GMAIL_CLEANUP_HOST"] = "m4"
        code, _, err = self._run(["apply"])
        self.assertEqual(code, 1)
        self.assertIn("lecture seule", err)

    def test_apply_dry_run_allowed_on_readonly_host(self):
        os.environ["GMAIL_CLEANUP_HOST"] = "m4"
        code, _, _ = self._run(["apply", "--dry-run"])
        self.assertEqual(code, 0)

    def test_stop_requested_returns_cleanly_and_unlocks(self):
        with mock.patch.object(gmail_cleanup, "phase_scan", side_effect=StopRequested("signal 2")):
            code, out, _ = self._run(["scan", "--dry-run"])
        self.assertEqual(code, 130)
        self.assertIn("arrêt demandé", out)
        with FileLock(Path(self.tmp.name) / "state.lock"):
            pass

    def test_whitelist_list_shows_four_layers(self):
        code, out, _ = self._run(["whitelist", "list"])
        self.assertEqual(code, 0)
        self.assertIn("défauts embarqués", out)
        self.assertIn("couche 4 (pdf, activée)", out)

    def test_whitelist_add_is_idempotent(self):
        target = Path(self.tmp.name) / "whitelist.d" / "local.txt"
        code, _, _ = self._run(["whitelist", "add", "--domain", "notaire.fr"])
        self.assertEqual(code, 0)
        self.assertIn("domain:notaire.fr", target.read_text(encoding="utf-8"))
        code, out, _ = self._run(["whitelist", "add", "--domain", "notaire.fr"])
        self.assertEqual(code, 0)
        self.assertIn("déjà présent", out)
        self.assertEqual(target.read_text(encoding="utf-8").count("domain:notaire.fr"), 1)

    def test_whitelist_add_rejects_invalid_regex(self):
        code, _, err = self._run(["whitelist", "add", "--regex", "(["])
        self.assertEqual(code, 1)
        self.assertIn("motif invalide", err)

    def test_whitelist_test_reports_pdf_protection(self):
        fixture = FIXTURES / "pdf_part1.eml"
        code, out, _ = self._run(["whitelist", "test", str(fixture)])
        self.assertEqual(code, 0)
        self.assertIn("protégé par la couche pièce PDF", out)

    def test_whitelist_test_reports_candidate(self):
        fixture = FIXTURES / "benign.eml"
        code, out, _ = self._run(["whitelist", "test", str(fixture)])
        self.assertEqual(code, 0)
        self.assertIn("non protégé", out)

    def test_limit_on_status_is_reported(self):
        code, _, err = self._run(["status", "--limit", "3"])
        self.assertEqual(code, 1)
        self.assertIn("--limit", err)


if __name__ == "__main__":
    unittest.main()
