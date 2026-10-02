"""Tests unitaires du squelette gmail-cleanup.

Lancement : `python3 -m unittest discover tests` depuis le dossier du module,
ou via le check Nix `gmail-cleanup`.
"""

import contextlib
import email
import imaplib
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
    SCAN_QUERY,
    SCHEMA_VERSION,
    Config,
    ConfigError,
    FileLock,
    GmailCleanupError,
    LockError,
    ScanRecord,
    StateError,
    StopRequested,
    analyze_message,
    bodystructure,
    connect,
    detect_host,
    extract_body,
    get_meta,
    header_addresses,
    header_sender,
    load_config,
    load_protected_senders,
    load_sent_threads,
    load_whitelist,
    migrate,
    open_db,
    parse_args,
    parse_fetch_item,
    parse_fetch_response,
    parse_internaldate,
    parse_special_use,
    protection_layer,
    read_secret,
    request_stop,
    reset_signal_handlers,
    resolve_special_use,
    run,
    run_scan,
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


# ---------------------------------------------------------------------------
# Double IMAP : reproduit les réponses d'imaplib (littéraux compris)
# ---------------------------------------------------------------------------

ALL_TOKEN = '"[Gmail]/Tous les messages"'
SENT_TOKEN = '"[Gmail]/Messages envoyes"'
TRASH_TOKEN = '"[Gmail]/Corbeille"'
IMPORTANT_TOKEN = '"[Gmail]/Importants"'
STARRED_TOKEN = '"[Gmail]/Suivis"'

LIST_LINES = [
    b'(\\HasNoChildren \\All) "/" "[Gmail]/Tous les messages"',
    b'(\\HasNoChildren \\Sent) "/" "[Gmail]/Messages envoyes"',
    b'(\\HasNoChildren \\Trash) "/" "[Gmail]/Corbeille"',
    b'(\\HasNoChildren \\Important) "/" "[Gmail]/Importants"',
    b'(\\HasNoChildren \\Starred) "/" "[Gmail]/Suivis"',
    b'(\\HasNoChildren) "/" "INBOX"',
]


def make_message(
    uid,
    *,
    msgid=None,
    threadid=None,
    from_addr="promo@example.com",
    from_name="",
    subject="Sujet",
    to=(),
    cc=(),
    labels=(),
    flags=(),
    internaldate="02-Oct-2020 12:00:00 +0000",
    size=1000,
    has_pdf=False,
    structure=None,
):
    return {
        "uid": uid,
        "msgid": str(msgid) if msgid is not None else str(1000 + uid),
        "threadid": str(threadid) if threadid is not None else str(500 + uid),
        "from_addr": from_addr,
        "from_name": from_name,
        "subject": subject,
        "to": list(to),
        "cc": list(cc),
        "labels": tuple(labels),
        "flags": tuple(flags),
        "internaldate": internaldate,
        "size": size,
        "has_pdf": has_pdf,
        "structure": structure,
    }


class FakeMailbox:
    def __init__(self, name, messages=(), uidvalidity=42):
        self.name = name
        self.uidvalidity = uidvalidity
        self.messages = [dict(message) for message in messages]

    @property
    def uids(self):
        return [message["uid"] for message in self.messages]


class FakeImap:
    """Client minimal au contrat imaplib, programmable et inspectable."""

    def __init__(
        self,
        mailboxes,
        *,
        capabilities=("IMAP4REV1", "X-GM-EXT-1"),
        list_lines=None,
        login_error=None,
    ):
        self.mailboxes = dict(mailboxes)
        self.capabilities = tuple(capabilities)
        self.list_lines = list(LIST_LINES if list_lines is None else list_lines)
        self.login_error = login_error
        self.selected = None
        self.readonly = None
        self.calls = []
        self.login_args = None
        self.logged_out = False
        self.overquota_remaining = 0

    def login(self, user, password):
        if self.login_error:
            raise imaplib.IMAP4.error(self.login_error)
        self.login_args = (user, password)
        return "OK", [b"connexion acceptee"]

    def capability(self):
        return "OK", [b" ".join(capability.encode() for capability in self.capabilities)]

    def list(self):
        return "OK", [
            line.encode("utf-8") if isinstance(line, str) else line for line in self.list_lines
        ]

    def select(self, mailbox, readonly=False):
        self.calls.append(("SELECT", mailbox, readonly))
        if mailbox not in self.mailboxes:
            return "NO", [b"no such mailbox"]
        self.selected = mailbox
        self.readonly = readonly
        return "OK", [str(len(self.mailboxes[mailbox].uids)).encode()]

    def response(self, code):
        if code == "UIDVALIDITY" and self.selected is not None:
            return "UIDVALIDITY", [str(self.mailboxes[self.selected].uidvalidity).encode()]
        return None, [None]

    def logout(self):
        self.logged_out = True
        return "BYE", [b"au revoir"]

    def uid(self, command, *args):
        args = tuple(arg for arg in args if arg is not None)
        self.calls.append(("UID", command, args))
        if command == "SEARCH":
            return self._search(args)
        if command == "FETCH":
            return self._fetch(args)
        raise AssertionError(f"commande UID inattendue: {command} {args}")

    def search_calls(self, key=None):
        return [
            args
            for _, command, args in self.calls
            if command == "SEARCH" and (key is None or (args and args[0] == key))
        ]

    def _selected(self):
        if self.selected is None:
            raise AssertionError("aucune boîte sélectionnée")
        return self.mailboxes[self.selected]

    def _search(self, args):
        mailbox = self._selected()
        if args and args[0] == "X-GM-RAW":
            return "OK", [b" ".join(str(uid).encode() for uid in mailbox.uids)]
        if args == ("ALL",):
            return "OK", [b" ".join(str(uid).encode() for uid in mailbox.uids)]
        raise AssertionError(f"critères SEARCH inattendus: {args}")

    def _fetch(self, args):
        idset, items = args
        if self.overquota_remaining and "X-GM-MSGID" in items:
            self.overquota_remaining -= 1
            raise imaplib.IMAP4.error("[OVERQUOTA] Too many messages")
        mailbox = self._selected()
        by_uid = {message["uid"]: message for message in mailbox.messages}
        requested = [by_uid[int(token)] for token in idset.split(",") if int(token) in by_uid]
        if "BODYSTRUCTURE" in items:
            return "OK", [self._structure(message) for message in requested]
        if "HEADER.FIELDS (TO CC)" in items:
            return "OK", self._literal_items(requested, "BODY[HEADER.FIELDS (TO CC)]", ("To", "Cc"))
        if "HEADER.FIELDS (FROM)" in items:
            return "OK", self._literal_items(requested, "BODY[HEADER.FIELDS (FROM)]", ("From",))
        if "X-GM-MSGID" in items:
            return "OK", self._literal_items(
                requested, "BODY[HEADER.FIELDS (FROM SUBJECT DATE)]", ("From", "Subject", "Date")
            )
        raise AssertionError(f"items FETCH inattendus: {items}")

    def _literal_items(self, messages, body_key, fields):
        data = []
        for message in messages:
            header = self._header(message, fields)
            data.append((self._prefix(message, body_key, len(header)), header))
            data.append(b")")
        return data

    def _prefix(self, message, body_key, literal_length):
        labels = " ".join(
            label if label.startswith("\\") else f'"{label}"' for label in message["labels"]
        )
        fields = [
            f"UID {message['uid']}",
            f"RFC822.SIZE {message['size']}",
            f'INTERNALDATE "{message["internaldate"]}"',
            f"FLAGS ({' '.join(message['flags'])})",
            f"X-GM-MSGID {message['msgid']}",
            f"X-GM-THRID {message['threadid']}",
            f"X-GM-LABELS ({labels})",
            f"{body_key} {{{literal_length}}}",
        ]
        return f"1 ({' '.join(fields)}".encode()

    def _structure(self, message):
        structure = message.get("structure")
        if structure is None:
            structure = (
                '("APPLICATION" "PDF" ("NAME" "facture.pdf"))'
                if message.get("has_pdf")
                else '("TEXT" "PLAIN" ("CHARSET" "UTF-8"))'
            )
        return f"1 (UID {message['uid']} BODYSTRUCTURE {structure})".encode()

    def _header(self, message, fields):
        lines = []
        if "From" in fields:
            if message.get("from_name"):
                lines.append(f'From: "{message["from_name"]}" <{message["from_addr"]}>')
            else:
                lines.append(f'From: {message["from_addr"]}')
        if "Subject" in fields:
            lines.append(f'Subject: {message["subject"]}')
        if "Date" in fields:
            lines.append("Date: Thu, 02 Oct 2020 12:00:00 +0000")
        if "To" in fields and message.get("to"):
            lines.append("To: " + ", ".join(message["to"]))
        if "Cc" in fields and message.get("cc"):
            lines.append("Cc: " + ", ".join(message["cc"]))
        return ("\r\n".join(lines) + "\r\n\r\n").encode()


def make_client(
    *,
    all_messages=(),
    sent_messages=(),
    important_messages=(),
    starred_messages=(),
    **kwargs,
):
    mailboxes = {
        ALL_TOKEN: FakeMailbox(ALL_TOKEN, all_messages),
        SENT_TOKEN: FakeMailbox(SENT_TOKEN, sent_messages),
        TRASH_TOKEN: FakeMailbox(TRASH_TOKEN),
        IMPORTANT_TOKEN: FakeMailbox(IMPORTANT_TOKEN, important_messages),
        STARRED_TOKEN: FakeMailbox(STARRED_TOKEN, starred_messages),
    }
    return FakeImap(mailboxes, **kwargs)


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

    def test_scan_budget_env_and_cli(self):
        default = load_config(
            parse_args(["--host", "hyper", "scan"]), env={"GMAIL_CLEANUP_HOST": "hyper"}
        )
        self.assertEqual(default.scan_budget_bytes, gmail_cleanup.DEFAULT_SCAN_BUDGET_BYTES)
        env = load_config(
            parse_args(["--host", "hyper", "scan"]),
            env={"GMAIL_CLEANUP_SCAN_BUDGET_BYTES": "4096"},
        )
        self.assertEqual(env.scan_budget_bytes, 4096)
        cli = load_config(
            parse_args(["--host", "hyper", "scan", "--max-bytes", "12"]), env={}
        )
        self.assertEqual(cli.scan_budget_bytes, 12)
        with self.assertRaises(ConfigError):
            load_config(
                parse_args(["--host", "hyper", "scan"]),
                env={"GMAIL_CLEANUP_SCAN_BUDGET_BYTES": "-1"},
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

    def test_protected_senders_table(self):
        conn = connect(self.db)
        self.addCleanup(conn.close)
        migrate(conn)
        columns = {row[1] for row in conn.execute("PRAGMA table_info(protected_senders)")}
        self.assertLessEqual({"addr", "protected_by", "refreshed_at"}, columns)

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


class SpecialUseTest(unittest.TestCase):
    def test_parse_list_response(self):
        found = parse_special_use(LIST_LINES)
        self.assertEqual(found["\\All"], ALL_TOKEN)
        self.assertEqual(found["\\Trash"], TRASH_TOKEN)
        self.assertEqual(found["\\Sent"], SENT_TOKEN)
        self.assertEqual(found["\\Important"], IMPORTANT_TOKEN)
        self.assertEqual(found["\\Starred"], STARRED_TOKEN)

    def test_flagged_alias_and_ignored_lines(self):
        lines = [line.replace(b"\\Starred", b"\\Flagged") for line in LIST_LINES]
        lines.append(b"ligne invalide")
        found = parse_special_use(lines)
        self.assertEqual(found["\\Starred"], STARRED_TOKEN)

    def test_resolve_requires_all_folders(self):
        client = FakeImap(
            {ALL_TOKEN: FakeMailbox(ALL_TOKEN)},
            list_lines=[line for line in LIST_LINES if b"\\Trash" not in line],
        )
        with self.assertRaises(GmailCleanupError) as ctx:
            resolve_special_use(client)
        self.assertIn("\\Trash", str(ctx.exception))


class ImapConnectionTest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.cfg = make_config(state_dir=Path(self.tmp.name))

    def test_requires_x_gm_ext(self):
        client = make_client(capabilities=("IMAP4REV1",))
        with self.assertRaises(GmailCleanupError) as ctx:
            gmail_cleanup.open_imap(self.cfg, "pw", factory=lambda *a, **k: client)
        self.assertIn("X-GM-EXT-1", str(ctx.exception))
        self.assertTrue(client.logged_out)

    def test_rejects_bad_login(self):
        client = make_client(login_error="AUTHENTICATIONFAILED")
        with self.assertRaises(GmailCleanupError) as ctx:
            gmail_cleanup.open_imap(self.cfg, "pw", factory=lambda *a, **k: client)
        self.assertIn("refusée", str(ctx.exception))
        self.assertTrue(client.logged_out)

    def test_logs_in_and_returns_client(self):
        client = make_client()
        opened = gmail_cleanup.open_imap(self.cfg, "pw", factory=lambda *a, **k: client)
        self.assertIs(opened, client)
        self.assertEqual(client.login_args, (self.cfg.account, "pw"))

    def test_read_secret_strips_whitespace(self):
        path = Path(self.tmp.name) / "secret"
        path.write_text("abcd efgh\nijkl mnop\n", encoding="utf-8")
        self.assertEqual(read_secret(path), "abcdefghijklmnop")

    def test_read_secret_missing(self):
        with self.assertRaises(GmailCleanupError):
            read_secret(Path(self.tmp.name) / "absent")


class FetchParsingTest(unittest.TestCase):
    def test_labels_with_spaces_and_parentheses(self):
        meta = (
            b'1 (UID 42 RFC822.SIZE 128 INTERNALDATE "02-Oct-2020 12:00:00 +0000" '
            b"FLAGS (\\Seen \\Important) X-GM-MSGID 999 X-GM-THRID 888 "
            b'X-GM-LABELS (\\Inbox "AI-cleanup/Quarantine" "Factures (2024)") '
            b"BODY[HEADER.FIELDS (FROM SUBJECT DATE)] {30}"
        )
        item = parse_fetch_item(meta, b"x" * 30)
        self.assertEqual(item.uid, 42)
        self.assertEqual(item.msgid, "999")
        self.assertEqual(item.threadid, "888")
        self.assertEqual(item.size, 128)
        self.assertEqual(item.labels, ("\\Inbox", "AI-cleanup/Quarantine", "Factures (2024)"))
        self.assertEqual(item.flags, ("\\Seen", "\\Important"))
        self.assertEqual(item.bytes_read, len(meta) + 30)

    def test_response_skips_closing_paren_and_garbage(self):
        data = [
            (b"1 (UID 7 X-GM-MSGID 8 X-GM-THRID 9 BODY[...] {0}", b""),
            b")",
            b"",
        ]
        items = parse_fetch_response(data)
        self.assertEqual([item.uid for item in items], [7])

    def test_internaldate_epoch(self):
        self.assertEqual(
            parse_internaldate(b'1 (UID 1 INTERNALDATE "02-Oct-2020 12:00:00 +0000")'),
            1601640000,
        )
        self.assertIsNone(parse_internaldate(b"1 (UID 1)"))

    def test_header_helpers(self):
        header = (
            b'From: "Prenom Nom" <A@Example.FR>\r\n'
            b"To: un@example.fr, deux@example.fr\r\n"
            b"Cc: trois@example.fr\r\n\r\n"
        )
        self.assertEqual(
            header_addresses(header, ("To", "Cc")),
            ["un@example.fr", "deux@example.fr", "trois@example.fr"],
        )
        self.assertEqual(header_sender(header), ("a@example.fr", "Prenom Nom"))


class ScanPhaseTest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = Path(self.tmp.name)
        self.conn = connect(self.root / "state.db")
        self.addCleanup(self.conn.close)
        migrate(self.conn)
        self.cfg = make_config(
            state_dir=self.root,
            whitelist_dir=self.root / "whitelist.d",
            nix_whitelist_path=self.root / "whitelist.json",
        )
        self.scan_args = parse_args(["--host", "hyper", "scan"])
        self.dry_args = parse_args(["--host", "hyper", "scan", "--dry-run"])

    def run_phase(self, client, *, args=None, cfg=None, **kwargs):
        return run_scan(cfg or self.cfg, args or self.scan_args, self.conn, client, **kwargs)

    def rows(self):
        return {row["msgid"]: row for row in self.conn.execute("SELECT * FROM messages")}

    def limited_cfg(self, scan_limit, **overrides):
        return make_config(
            state_dir=self.root,
            whitelist_dir=self.root / "whitelist.d",
            nix_whitelist_path=self.root / "whitelist.json",
            limits={"scan": scan_limit, "classify": 10, "apply": 0, "purge": 10},
            **overrides,
        )

    def test_scan_targets_all_mail_with_gmail_query(self):
        client = make_client(all_messages=[make_message(1)])
        self.run_phase(client)
        raw_searches = client.search_calls("X-GM-RAW")
        self.assertEqual(len(raw_searches), 1)
        self.assertEqual(raw_searches[0], ("X-GM-RAW", f'"{SCAN_QUERY}"'))
        self.assertNotIn("in:anywhere", SCAN_QUERY)
        selected = [call[1] for call in client.calls if call[0] == "SELECT"]
        self.assertEqual(selected, [SENT_TOKEN, IMPORTANT_TOKEN, STARRED_TOKEN, ALL_TOKEN])
        self.assertTrue(all(call[2] for call in client.calls if call[0] == "SELECT"))

    def test_scan_classifies_and_stores_pending(self):
        client = make_client(
            all_messages=[
                make_message(1, from_addr="promo@example.com"),
                make_message(2, from_addr="service@impots.gouv.fr"),
                make_message(3, from_addr="ami@example.net", threadid="500"),
                make_message(4, from_addr="known@corp.fr"),
                make_message(5, from_addr="vic@example.com", labels=("\\Important",)),
                make_message(6, from_addr="fact@boutique.com", has_pdf=True),
            ],
            sent_messages=[make_message(90, threadid="500", to=["destinataire@example.org"])],
            important_messages=[make_message(91, from_addr="known@corp.fr")],
        )
        stats = self.run_phase(client)
        rows = self.rows()
        self.assertEqual(len(rows), 6)
        self.assertEqual(stats.processed, 6)
        self.assertEqual(stats.protected, 5)
        self.assertEqual(stats.candidates, 1)
        self.assertEqual(stats.layers["pdf"], 1)

        candidate = rows["1001"]
        self.assertEqual(candidate["protected"], 0)
        self.assertIsNone(candidate["decision"])
        self.assertEqual(rows["1002"]["protected_by"], "defaults")
        self.assertEqual(rows["1003"]["protected_by"], "sent")
        self.assertEqual(rows["1004"]["protected_by"], "senders")
        self.assertEqual(rows["1005"]["protected_by"], "important")
        self.assertEqual(rows["1006"]["protected_by"], "pdf")
        self.assertEqual(rows["1006"]["has_pdf"], 1)
        self.assertEqual(candidate["subject"], "Sujet")
        self.assertEqual(candidate["uidvalidity"], 42)

    def test_scan_persists_sent_threads_and_registry(self):
        client = make_client(
            all_messages=[make_message(1, from_addr="ami@example.net", threadid="777")],
            sent_messages=[
                make_message(
                    90,
                    threadid="777",
                    to=["destinataire@example.org"],
                    cc=["copie@example.net"],
                )
            ],
            starred_messages=[make_message(91, from_addr="star@example.com")],
        )
        self.run_phase(client)
        self.assertIn("777", load_sent_threads(self.conn))
        registry = load_protected_senders(self.conn)
        self.assertEqual(registry["destinataire@example.org"], "sent")
        self.assertEqual(registry["copie@example.net"], "sent")
        self.assertEqual(registry["star@example.com"], "starred")
        row = self.conn.execute(
            "SELECT protected_by FROM messages WHERE msgid = ?", ("1001",)
        ).fetchone()
        self.assertEqual(row["protected_by"], "sent")

    def test_scan_resumes_after_limit(self):
        client = make_client(all_messages=[make_message(uid) for uid in range(1, 5)])
        cfg = self.limited_cfg(2)
        first = self.run_phase(client, cfg=cfg)
        self.assertEqual(first.processed, 2)
        cursor = json.loads(get_meta(self.conn, "scan_cursor"))
        self.assertEqual(cursor["last_uid"], 2)
        second = self.run_phase(client, cfg=cfg)
        self.assertEqual(second.processed, 2)
        self.assertEqual(self.conn.execute("SELECT COUNT(*) FROM messages").fetchone()[0], 4)
        cursor = json.loads(get_meta(self.conn, "scan_cursor"))
        self.assertEqual(cursor["last_uid"], 0)

    def test_scan_restarts_when_uidvalidity_changes(self):
        client = make_client(all_messages=[make_message(uid) for uid in range(1, 5)])
        cfg = self.limited_cfg(2)
        self.run_phase(client, cfg=cfg)
        set_meta(self.conn, "scan_cursor", json.dumps({"uidvalidity": 1, "last_uid": 4}))
        stats = self.run_phase(client, cfg=cfg)
        self.assertEqual(stats.total, 4)
        self.assertEqual(stats.processed, 2)

    def test_scan_stops_on_byte_budget(self):
        client = make_client(all_messages=[make_message(uid) for uid in range(1, 5)])
        with mock.patch.object(gmail_cleanup, "IMAP_BATCH", 2):
            stats = self.run_phase(client, cfg=self.limited_cfg(0, scan_budget_bytes=1))
        self.assertEqual(stats.stopped, "budget")
        self.assertEqual(stats.processed, 2)
        cursor = json.loads(get_meta(self.conn, "scan_cursor"))
        self.assertEqual(cursor["last_uid"], 2)

    def test_scan_backs_off_on_overquota(self):
        client = make_client(all_messages=[make_message(1)])
        client.overquota_remaining = 2
        sleeps = []
        stats = self.run_phase(client, sleep=sleeps.append)
        self.assertEqual(sleeps, [5.0, 10.0])
        self.assertEqual(stats.processed, 1)

    def test_scan_dry_run_writes_nothing(self):
        client = make_client(
            all_messages=[make_message(1)],
            sent_messages=[make_message(90, to=["destinataire@example.org"])],
        )
        stats = self.run_phase(client, args=self.dry_args)
        self.assertEqual(stats.processed, 1)
        self.assertEqual(self.conn.execute("SELECT COUNT(*) FROM messages").fetchone()[0], 0)
        self.assertEqual(self.conn.execute("SELECT COUNT(*) FROM sent_threads").fetchone()[0], 0)
        self.assertEqual(
            self.conn.execute("SELECT COUNT(*) FROM protected_senders").fetchone()[0], 0
        )
        self.assertIsNone(get_meta(self.conn, "scan_cursor"))
        self.assertIsNone(get_meta(self.conn, "last_scan"))

    def test_scan_reports_volume_estimate(self):
        client = make_client(
            all_messages=[
                make_message(1),
                make_message(2, from_addr="service@impots.gouv.fr"),
            ]
        )
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            self.run_phase(client, args=self.dry_args)
        text = out.getvalue()
        self.assertIn("message(s) ciblé(s)", text)
        self.assertIn("protégés 1", text)
        self.assertIn("candidats 1", text)
        self.assertIn("estimation totale", text)
        self.assertIn("dry-run", text)

    def test_protection_layer_priority(self):
        whitelist = load_whitelist(self.cfg)
        base = {
            "uid": 1,
            "msgid": "1",
            "threadid": "10",
            "size": 100,
            "internaldate": None,
            "flags": (),
            "labels": (),
            "from_addr": "promo@example.com",
            "from_name": "",
            "subject": "Sujet",
        }
        record = ScanRecord(**base)
        self.assertIsNone(protection_layer(record, whitelist, set(), {}))
        self.assertEqual(protection_layer(record, whitelist, {"10"}, {}), "sent")
        self.assertEqual(
            protection_layer(record, whitelist, set(), {"promo@example.com": "sent"}),
            "senders",
        )
        self.assertEqual(
            protection_layer(
                ScanRecord(**{**base, "labels": ("\\Important",)}), whitelist, {"10"}, {}
            ),
            "important",
        )
        self.assertEqual(
            protection_layer(
                ScanRecord(**{**base, "flags": ("\\Flagged",)}), whitelist, {"10"}, {}
            ),
            "starred",
        )
        admin = ScanRecord(**{**base, "from_addr": "x@impots.gouv.fr"})
        self.assertEqual(protection_layer(admin, whitelist, set(), {}), "defaults")


class RunTest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.secret = Path(self.tmp.name) / "app-password"
        self.secret.write_text("dummy-password", encoding="utf-8")
        self.env = mock.patch.dict(
            os.environ,
            {
                "GMAIL_CLEANUP_STATE_DIR": self.tmp.name,
                "GMAIL_CLEANUP_HOST": "hyper",
                "GMAIL_CLEANUP_SECRET": str(self.secret),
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

    def _patch_imap(self, client):
        patcher = mock.patch.object(gmail_cleanup, "open_imap", return_value=client)
        patcher.start()
        self.addCleanup(patcher.stop)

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
        for command in ("classify", "apply", "purge"):
            with self.subTest(command=command):
                code, out, _ = self._run([command, "--dry-run"])
                self.assertEqual(code, 0)
                self.assertIn(f"phase {command}", out)

    def test_scan_creates_state_and_releases_lock(self):
        client = make_client(all_messages=[make_message(1)])
        self._patch_imap(client)
        code, out, _ = self._run(["scan", "--dry-run"])
        self.assertEqual(code, 0)
        self.assertIn("dry-run", out)
        self.assertTrue((Path(self.tmp.name) / "state.db").exists())
        with FileLock(Path(self.tmp.name) / "state.lock"):
            pass

    def test_scan_closes_imap_connection(self):
        client = make_client(all_messages=[make_message(1)])
        self._patch_imap(client)
        code, _, _ = self._run(["scan", "--dry-run"])
        self.assertEqual(code, 0)
        self.assertTrue(client.logged_out)

    def test_status_after_scan_reads_state(self):
        client = make_client(all_messages=[make_message(1)])
        self._patch_imap(client)
        self._run(["scan"])
        code, out, _ = self._run(["status"])
        self.assertEqual(code, 0)
        self.assertIn("messages", out)
        self.assertIn("1 (protégés 0, à classer 1)", out)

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
