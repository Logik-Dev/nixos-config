"""Tests unitaires du squelette gmail-cleanup.

Lancement : `python3 -m unittest discover tests` depuis le dossier du module,
ou via le check Nix `gmail-cleanup`.
"""

import contextlib
import io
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
    SCHEMA_VERSION,
    Config,
    ConfigError,
    FileLock,
    LockError,
    StateError,
    StopRequested,
    connect,
    detect_host,
    get_meta,
    load_config,
    migrate,
    open_db,
    parse_args,
    request_stop,
    reset_signal_handlers,
    run,
    set_meta,
)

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
        "archive_dir": Path("/tmp/gmail-cleanup-test/archive"),
        "ollama_url": "http://127.0.0.1:11434",
        "models": ("modele-a", "modele-b"),
        "label": "Test/Quarantine",
        "confidence": 90,
        "min_age_days": 365,
        "purge_delay_days": 7,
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
            {"GMAIL_CLEANUP_STATE_DIR": self.tmp.name, "GMAIL_CLEANUP_HOST": "hyper"},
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

    def test_whitelist_stub_returns_zero(self):
        code, out, _ = self._run(["whitelist", "list"])
        self.assertEqual(code, 0)
        self.assertIn("whitelist list", out)

    def test_limit_on_status_is_reported(self):
        code, _, err = self._run(["status", "--limit", "3"])
        self.assertEqual(code, 1)
        self.assertIn("--limit", err)


if __name__ == "__main__":
    unittest.main()
