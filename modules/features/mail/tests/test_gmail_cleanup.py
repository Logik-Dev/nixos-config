"""Tests unitaires du squelette gmail-cleanup.

Lancement : `python3 -m unittest discover tests` depuis le dossier du module,
ou via le check Nix `gmail-cleanup`.
"""

import contextlib
import csv
import email
import imaplib
import io
import json
import os
import re
import signal
import sys
import tempfile
import unittest
import urllib.error
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))

import gmail_cleanup
from gmail_cleanup import (
    CSV_COLUMNS,
    DEFAULT_WHITELIST,
    MESSAGE_UPSERT,
    PURGE_ACTION,
    SAMPLE_STRATA,
    SCAN_QUERY_FILTERS,
    SCHEMA_VERSION,
    SWEEP_THRESHOLDS,
    ArchiveError,
    Config,
    ConfigError,
    FileLock,
    GmailCleanupError,
    LockError,
    ModelError,
    ModelResponseError,
    ModelTransportError,
    MutationBlocked,
    ScanRecord,
    StateError,
    StopRequested,
    analyze_message,
    archive_for_purge,
    archive_message,
    archive_path,
    bodystructure,
    build_sample,
    check_archive,
    check_mutation_allowed,
    combine_verdicts,
    connect,
    detect_host,
    extract_body,
    fetch_model_digests,
    fetch_raw_message,
    get_meta,
    header_addresses,
    header_sender,
    load_config,
    load_eval_digests,
    load_eval_record,
    load_protected_senders,
    load_purge_candidates,
    load_sent_threads,
    load_whitelist,
    migrate,
    ollama_chat,
    open_db,
    parse_args,
    parse_fetch_item,
    parse_fetch_response,
    parse_internaldate,
    parse_special_use,
    parse_verdict,
    protection_layer,
    read_archive,
    read_secret,
    recompute_decisions,
    request_stop,
    reset_signal_handlers,
    resolve_special_use,
    retained_threshold,
    run,
    run_apply,
    run_classify,
    run_eval,
    run_purge,
    run_sample,
    run_scan,
    scan_query,
    select_text_part,
    set_meta,
    strip_html,
    verify_archive,
    write_archive,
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
    "gmail_category",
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


MESSAGE_COLUMNS = (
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
    "first_seen",
    "last_checked",
    "gmail_category",
)


def staged_uid(msgid):
    text = str(msgid)
    if text.isdigit():
        return int(text)
    return int.from_bytes(text.encode("utf-8")[:4].ljust(4, b"0"), "big")


def insert_message(conn, msgid, **overrides):
    values = {
        "msgid": str(msgid),
        "threadid": f"th-{msgid}",
        "uid": staged_uid(msgid),
        "uidvalidity": 42,
        "internaldate": 1601640000,
        "from_addr": "promo@example.com",
        "from_name": "",
        "subject": "Sujet",
        "size": 1000,
        "labels": "[]",
        "has_pdf": 0,
        "protected": 0,
        "protected_by": None,
        "first_seen": 1,
        "last_checked": 1,
        "gmail_category": None,
    }
    values.update(overrides)
    conn.execute(MESSAGE_UPSERT, tuple(values[column] for column in MESSAGE_COLUMNS))
    extra = {
        key: value for key, value in overrides.items() if key not in MESSAGE_COLUMNS
    }
    if extra:
        assignments = ", ".join(f"{column} = ?" for column in extra)
        conn.execute(
            f"UPDATE messages SET {assignments} WHERE msgid = ?",
            (*extra.values(), values["msgid"]),
        )
    conn.commit()


def reply(decision, confidence, category="cat", reason="raison"):
    raw = json.dumps(
        {
            "decision": decision,
            "confidence": confidence,
            "category": category,
            "reason": reason,
        }
    )
    return parse_verdict(raw)


def sender_from_prompt(messages):
    match = re.search(
        r"^Expéditeur : (?:.*?<([^>]+)>|(.+))$", messages[-1]["content"], re.M
    )
    if match is None:
        return "?"
    return (match.group(1) or match.group(2)).strip()


class FakeChat:
    """Double de `ollama_chat` : réponses programmées par (modèle, expéditeur)."""

    def __init__(self, answers, default=None):
        self.answers = dict(answers)
        self.default = default
        self.calls = []

    def __call__(self, cfg, model, messages):
        sender = sender_from_prompt(messages)
        self.calls.append((model, sender))
        if (model, sender) not in self.answers:
            if self.default is None:
                raise AssertionError(f"réponse non prévue pour {model}/{sender}")
            outcome = self.default
        else:
            outcome = self.answers[(model, sender)]
        if isinstance(outcome, Exception):
            raise outcome
        return outcome


def write_eval_csv(path, rows):
    with open(path, "w", newline="", encoding="utf-8") as handle:
        writer = csv.DictWriter(handle, fieldnames=list(CSV_COLUMNS))
        writer.writeheader()
        for row in rows:
            values = {column: "" for column in CSV_COLUMNS}
            values.update(row)
            writer.writerow(values)
    return path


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
    category=None,
    internaldate="02-Oct-2020 12:00:00 +0000",
    size=1000,
    has_pdf=False,
    structure=None,
    raw=None,
):
    if raw is None:
        raw = (
            f"From: {from_addr}\r\n"
            f"Subject: {subject}\r\n"
            "Date: Thu, 02 Oct 2020 12:00:00 +0000\r\n"
            "\r\n"
            "Corps du message.\r\n"
        ).encode("utf-8")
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
        "category": category,
        "internaldate": internaldate,
        "size": size,
        "has_pdf": has_pdf,
        "structure": structure,
        "raw": raw,
    }


def parse_label_list(value: str) -> str:
    """Décode un argument STORE `("label")` en label brut."""
    text = value.strip()
    if text.startswith("(") and text.endswith(")"):
        text = text[1:-1].strip()
    if text.startswith('"') and text.endswith('"'):
        text = text[1:-1]
    out = []
    index = 0
    while index < len(text):
        char = text[index]
        if char == "\\" and index + 1 < len(text):
            out.append(text[index + 1])
            index += 2
        else:
            out.append(char)
            index += 1
    return "".join(out)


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
        self.store_mutates = True
        self.raise_on_store_uid = None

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
        if command == "STORE":
            return self._store(args)
        raise AssertionError(f"commande UID inattendue: {command} {args}")

    def search_calls(self, key=None):
        return [
            args
            for _, command, args in self.calls
            if command == "SEARCH" and (key is None or (args and args[0] == key))
        ]

    def store_calls(self, uid=None):
        return [
            args
            for _, command, args in self.calls
            if command == "STORE" and (uid is None or int(args[0]) == uid)
        ]

    def _selected(self):
        if self.selected is None:
            raise AssertionError("aucune boîte sélectionnée")
        return self.mailboxes[self.selected]

    def _search(self, args):
        mailbox = self._selected()
        if args and args[0] == "X-GM-RAW":
            query = args[1] if len(args) > 1 else ""
            if isinstance(query, str) and query.startswith('"label:'):
                wanted = query[len('"label:') :].rstrip('"')
                return "OK", [
                    b" ".join(
                        str(message["uid"]).encode()
                        for message in mailbox.messages
                        if wanted in message["labels"]
                    )
                ]
            if isinstance(query, str) and query.startswith('"category:'):
                wanted = query[len('"category:') :].rstrip('"')
                return "OK", [
                    b" ".join(
                        str(message["uid"]).encode()
                        for message in mailbox.messages
                        if message.get("category") == wanted
                    )
                ]
            return "OK", [b" ".join(str(uid).encode() for uid in mailbox.uids)]
        if args and args[0] == "X-GM-MSGID":
            wanted = args[1]
            return "OK", [
                b" ".join(
                    str(message["uid"]).encode()
                    for message in mailbox.messages
                    if message["msgid"] == wanted
                )
            ]
        if args == ("ALL",):
            return "OK", [b" ".join(str(uid).encode() for uid in mailbox.uids)]
        raise AssertionError(f"critères SEARCH inattendus: {args}")

    def _store(self, args):
        if self.readonly:
            return "NO", [b"mailbox is read-only"]
        uid_text, operation, label_list = args
        if operation not in ("+X-GM-LABELS", "-X-GM-LABELS"):
            raise AssertionError(f"opération STORE inattendue: {operation}")
        uid = int(uid_text)
        if self.raise_on_store_uid == uid:
            raise StopRequested("interruption simulée")
        label = parse_label_list(label_list)
        if self.store_mutates:
            mailbox = self._selected()
            for message in mailbox.messages:
                if message["uid"] != uid:
                    continue
                labels = list(message["labels"])
                if operation == "+X-GM-LABELS":
                    if label not in labels:
                        labels.append(label)
                elif label in labels:
                    labels.remove(label)
                message["labels"] = tuple(labels)
                if label == "\\Trash":
                    self._move_for_trash(mailbox, message, operation)
        return "OK", [b"STORE completed"]

    def _move_for_trash(self, mailbox, message, operation):
        """Gmail retire un message de \\All quand le label \\Trash est posé."""
        trash = self.mailboxes.get(TRASH_TOKEN)
        allbox = self.mailboxes.get(ALL_TOKEN)
        if operation == "+X-GM-LABELS" and mailbox.name != TRASH_TOKEN:
            mailbox.messages = [item for item in mailbox.messages if item is not message]
            if trash is not None and not any(
                item["msgid"] == message["msgid"] for item in trash.messages
            ):
                trash.messages.append(dict(message))
        elif operation == "-X-GM-LABELS" and mailbox.name == TRASH_TOKEN:
            mailbox.messages = [item for item in mailbox.messages if item is not message]
            if allbox is not None and not any(
                item["msgid"] == message["msgid"] for item in allbox.messages
            ):
                allbox.messages.append(dict(message))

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
        if "BODY.PEEK[]" in items:
            return "OK", self._raw_items(requested)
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

    def _raw_items(self, messages):
        data = []
        for message in messages:
            raw = message["raw"]
            data.append((self._prefix(message, "BODY[]", len(raw)), raw))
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
    trash_messages=(),
    important_messages=(),
    starred_messages=(),
    **kwargs,
):
    mailboxes = {
        ALL_TOKEN: FakeMailbox(ALL_TOKEN, all_messages),
        SENT_TOKEN: FakeMailbox(SENT_TOKEN, sent_messages),
        TRASH_TOKEN: FakeMailbox(TRASH_TOKEN, trash_messages),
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

    def test_delete_categories_env(self):
        cfg = load_config(
            parse_args(["--host", "hyper", "status"]),
            env={"GMAIL_CLEANUP_DELETE_CATEGORIES": "promotions, category:social ,UpDaTeS"},
        )
        self.assertEqual(cfg.delete_categories, ("promotions", "social", "updates"))
        self.assertEqual(
            load_config(parse_args(["--host", "hyper", "status"]), env={}).delete_categories,
            (),
        )
        with self.assertRaises(ConfigError):
            load_config(
                parse_args(["--host", "hyper", "status"]),
                env={"GMAIL_CLEANUP_DELETE_CATEGORIES": "spam"},
            )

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
        return {
            row["msgid"]: row for row in self.conn.execute("SELECT * FROM messages")
        }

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
        self.assertEqual(raw_searches[0], ("X-GM-RAW", f'"{scan_query(self.cfg.min_age_days)}"'))
        self.assertNotIn("in:anywhere", scan_query(self.cfg.min_age_days))
        selected = [call[1] for call in client.calls if call[0] == "SELECT"]
        self.assertEqual(selected, [SENT_TOKEN, IMPORTANT_TOKEN, STARRED_TOKEN, ALL_TOKEN])
        self.assertTrue(all(call[2] for call in client.calls if call[0] == "SELECT"))

    def test_scan_query_age_bound(self):
        self.assertEqual(scan_query(0), SCAN_QUERY_FILTERS)
        self.assertNotIn("older_than", scan_query(0))
        self.assertTrue(scan_query(365).startswith("older_than:365d "))

    def test_scan_without_age_bound_queries_whole_mailbox(self):
        cfg = self.limited_cfg(0, min_age_days=0)
        client = make_client(all_messages=[make_message(1)])
        self.run_phase(client, cfg=cfg)
        self.assertEqual(
            client.search_calls("X-GM-RAW"),
            [("X-GM-RAW", f'"{SCAN_QUERY_FILTERS}"')],
        )

    def test_scan_stores_gmail_categories(self):
        cfg = self.limited_cfg(0, delete_categories=("promotions", "updates"))
        client = make_client(
            all_messages=[
                make_message(1, category="promotions"),
                make_message(2, category="updates"),
                make_message(3),
            ]
        )
        self.run_phase(client, cfg=cfg)
        rows = self.rows()
        self.assertEqual(rows["1001"]["gmail_category"], "promotions")
        self.assertEqual(rows["1002"]["gmail_category"], "updates")
        self.assertIsNone(rows["1003"]["gmail_category"])
        queries = [args[1] for args in client.search_calls("X-GM-RAW")]
        self.assertIn('"category:promotions"', queries)
        self.assertIn('"category:updates"', queries)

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


class FakeResponse:
    def __init__(self, payload):
        self.payload = payload.encode("utf-8") if isinstance(payload, str) else payload

    def read(self):
        return self.payload

    def __enter__(self):
        return self

    def __exit__(self, *exc_info):
        return False


class OllamaClientTest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.cfg = make_config(
            state_dir=Path(self.tmp.name), ollama_url="http://127.0.0.1:11434/"
        )

    def test_chat_payload_is_deterministic_json(self):
        captured = {}

        def opener(request, timeout=None):
            captured["url"] = request.full_url
            captured["body"] = json.loads(request.data.decode("utf-8"))
            answer = json.dumps(
                {
                    "decision": "not important",
                    "confidence": 120,
                    "category": "promo",
                    "reason": "publicité",
                }
            )
            return FakeResponse(json.dumps({"message": {"content": answer}}))

        verdict = ollama_chat(
            self.cfg, "qwen3:8b", [{"role": "user", "content": "x"}], opener=opener
        )
        self.assertEqual(captured["url"], "http://127.0.0.1:11434/api/chat")
        body = captured["body"]
        self.assertEqual(body["model"], "qwen3:8b")
        self.assertFalse(body["stream"])
        self.assertFalse(body["think"])
        self.assertEqual(body["format"], "json")
        self.assertEqual(body["options"], {"temperature": 0})
        self.assertEqual(verdict.decision, "NOT_IMPORTANT")
        self.assertEqual(verdict.confidence, 100)
        self.assertEqual(verdict.category, "promo")

    def test_chat_http_error_is_transport_error(self):
        def opener(request, timeout=None):
            raise urllib.error.HTTPError(
                request.full_url, 500, "boom", {}, io.BytesIO(b"nope")
            )

        with self.assertRaises(ModelTransportError):
            ollama_chat(self.cfg, "modele-a", [], opener=opener)

    def test_parse_verdict_defaults_to_unsure(self):
        self.assertEqual(
            parse_verdict('{"decision": "PEUT-ETRE", "confidence": 80}').decision,
            "UNSURE",
        )
        self.assertEqual(parse_verdict('{"decision": "IMPORTANT"}').confidence, 0)
        with self.assertRaises(ModelResponseError):
            parse_verdict("pas du json")

    def test_fetch_model_digests(self):
        def opener(request, timeout=None):
            self.assertEqual(request.full_url, "http://127.0.0.1:11434/api/tags")
            return FakeResponse(
                json.dumps(
                    {
                        "models": [
                            {"name": "modele-a", "digest": "sha256:aaa"},
                            {"model": "modele-b", "digest": "sha256:bbb"},
                        ]
                    }
                )
            )

        self.assertEqual(
            fetch_model_digests(self.cfg, opener=opener),
            {"modele-a": "sha256:aaa", "modele-b": "sha256:bbb"},
        )

    def test_fetch_model_digests_missing_model(self):
        def opener(request, timeout=None):
            return FakeResponse(
                json.dumps({"models": [{"name": "modele-a", "digest": "x"}]})
            )

        with self.assertRaises(ModelError) as ctx:
            fetch_model_digests(self.cfg, opener=opener)
        self.assertIn("modele-b", str(ctx.exception))


class DigestGateTest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.conn = connect(Path(self.tmp.name) / "state.db")
        self.addCleanup(self.conn.close)
        migrate(self.conn)
        self.cfg = make_config(state_dir=Path(self.tmp.name))
        self.digests = {"modele-a": "sha256:aaa", "modele-b": "sha256:bbb"}

    def accept(self, digests=None, accepted=True):
        set_meta(self.conn, "eval_digests", json.dumps(digests or self.digests))
        set_meta(self.conn, "eval_acceptance", json.dumps({"accepted": accepted}))

    def test_refuses_without_eval(self):
        with self.assertRaises(MutationBlocked) as ctx:
            check_mutation_allowed(self.conn, self.cfg, live_digests=self.digests)
        self.assertIn("aucune évaluation", str(ctx.exception))

    def test_refuses_when_criterion_not_met(self):
        self.accept(accepted=False)
        with self.assertRaises(MutationBlocked) as ctx:
            check_mutation_allowed(self.conn, self.cfg, live_digests=self.digests)
        self.assertIn("critère", str(ctx.exception))

    def test_refuses_on_changed_digest(self):
        self.accept()
        changed = {**self.digests, "modele-b": "sha256:bbb2"}
        with self.assertRaises(MutationBlocked) as ctx:
            check_mutation_allowed(self.conn, self.cfg, live_digests=changed)
        self.assertIn("modele-b", str(ctx.exception))

    def test_allows_fresh_accepted_eval(self):
        self.accept()
        check_mutation_allowed(self.conn, self.cfg, live_digests=self.digests)


class ClassifyPhaseTest(unittest.TestCase):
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
        self.args = parse_args(["--host", "hyper", "classify"])
        self.dry = parse_args(["--host", "hyper", "classify", "--dry-run"])
        self.digests = {"modele-a": "sha256:aaa", "modele-b": "sha256:bbb"}

    def run_phase(self, chat, *, args=None, cfg=None):
        return run_classify(
            cfg or self.cfg,
            args or self.args,
            self.conn,
            chat=chat,
            digests=self.digests,
            now=1000,
        )

    def rows(self):
        return {
            row["msgid"]: row for row in self.conn.execute("SELECT * FROM messages")
        }

    def test_two_grouped_passes_and_storage(self):
        insert_message(self.conn, 1, from_addr="a@example.fr")
        insert_message(self.conn, 2, from_addr="a@example.fr")
        insert_message(self.conn, 3, from_addr="b@example.fr")
        chat = FakeChat(
            {
                ("modele-a", "a@example.fr"): reply("NOT_IMPORTANT", 99),
                ("modele-a", "b@example.fr"): reply("NOT_IMPORTANT", 98),
                ("modele-b", "a@example.fr"): reply("NOT_IMPORTANT", 97),
                ("modele-b", "b@example.fr"): reply("NOT_IMPORTANT", 96),
            }
        )
        stats = self.run_phase(chat)
        self.assertEqual(
            [model for model, _ in chat.calls],
            ["modele-a", "modele-a", "modele-b", "modele-b"],
        )
        self.assertEqual(stats.decisions, {"NOT_IMPORTANT": 3})
        row = self.rows()["1"]
        self.assertEqual(row["decision"], "NOT_IMPORTANT")
        self.assertEqual((row["conf_a"], row["conf_b"]), (99, 97))
        self.assertEqual((row["model_a"], row["model_b"]), ("modele-a", "modele-b"))
        self.assertEqual(json.loads(row["raw_a"])["decision"], "NOT_IMPORTANT")
        self.assertEqual(json.loads(row["raw_b"])["confidence"], 97)
        self.assertEqual(self.rows()["3"]["decision"], "NOT_IMPORTANT")

    def test_categories_decided_without_model(self):
        cfg = make_config(
            state_dir=self.root,
            whitelist_dir=self.root / "whitelist.d",
            nix_whitelist_path=self.root / "whitelist.json",
            delete_categories=("promotions",),
        )
        insert_message(self.conn, 1, gmail_category="promotions")
        insert_message(self.conn, 2)
        chat = FakeChat(
            {
                ("modele-a", "promo@example.com"): reply("IMPORTANT", 99),
                ("modele-b", "promo@example.com"): reply("IMPORTANT", 99),
            }
        )
        stats = self.run_phase(chat, cfg=cfg)
        rows = self.rows()
        self.assertEqual(rows["1"]["decision"], "NOT_IMPORTANT")
        self.assertEqual(rows["1"]["category"], "gmail:promotions")
        self.assertEqual(rows["2"]["decision"], "IMPORTANT")
        self.assertEqual(stats.decisions, {"NOT_IMPORTANT": 1, "IMPORTANT": 1})
        self.assertEqual([model for model, _ in chat.calls], ["modele-a", "modele-b"])

    def test_combined_decision_rules(self):
        insert_message(self.conn, 1, from_addr="accord@example.fr")
        insert_message(self.conn, 2, from_addr="desaccord@example.fr")
        insert_message(self.conn, 3, from_addr="doute@example.fr")
        self.assertEqual(
            combine_verdicts(
                reply("NOT_IMPORTANT", 95), reply("NOT_IMPORTANT", 95), 90
            )[0],
            "NOT_IMPORTANT",
        )
        self.assertEqual(
            combine_verdicts(reply("IMPORTANT", 60), reply("NOT_IMPORTANT", 99), 90)[0],
            "IMPORTANT",
        )
        self.assertEqual(
            combine_verdicts(
                reply("NOT_IMPORTANT", 60), reply("NOT_IMPORTANT", 99), 90
            )[0],
            "UNSURE",
        )
        chat = FakeChat(
            {
                ("modele-a", "accord@example.fr"): reply("NOT_IMPORTANT", 95),
                ("modele-b", "accord@example.fr"): reply("NOT_IMPORTANT", 95),
                ("modele-a", "desaccord@example.fr"): reply("IMPORTANT", 60),
                ("modele-b", "desaccord@example.fr"): reply("NOT_IMPORTANT", 99),
                ("modele-a", "doute@example.fr"): reply("NOT_IMPORTANT", 60),
                ("modele-b", "doute@example.fr"): reply("NOT_IMPORTANT", 99),
            }
        )
        self.run_phase(chat)
        rows = self.rows()
        self.assertEqual(rows["1"]["decision"], "NOT_IMPORTANT")
        self.assertEqual(rows["2"]["decision"], "IMPORTANT")
        self.assertEqual(rows["3"]["decision"], "UNSURE")

    def test_transport_error_leaves_pending_then_retries(self):
        insert_message(self.conn, 1, from_addr="ko@example.fr")
        insert_message(self.conn, 2, from_addr="ok@example.fr")
        chat = FakeChat(
            {
                ("modele-a", "ko@example.fr"): ModelTransportError("injoignable"),
                ("modele-b", "ko@example.fr"): reply("NOT_IMPORTANT", 99),
                ("modele-a", "ok@example.fr"): reply("NOT_IMPORTANT", 99),
                ("modele-b", "ok@example.fr"): reply("NOT_IMPORTANT", 99),
            }
        )
        stats = self.run_phase(chat)
        self.assertEqual(stats.errors, 1)
        self.assertIsNone(self.rows()["1"]["decision"])
        self.assertEqual(self.rows()["2"]["decision"], "NOT_IMPORTANT")

        retry = FakeChat(
            {
                ("modele-a", "ko@example.fr"): reply("NOT_IMPORTANT", 99),
                ("modele-b", "ko@example.fr"): reply("NOT_IMPORTANT", 99),
            }
        )
        stats = self.run_phase(retry)
        self.assertEqual(stats.rows, 1)
        self.assertEqual(self.rows()["1"]["decision"], "NOT_IMPORTANT")

    def test_malformed_response_is_unsure_with_raw(self):
        insert_message(self.conn, 1, from_addr="brut@example.fr")
        chat = FakeChat(
            {
                ("modele-a", "brut@example.fr"): reply("NOT_IMPORTANT", 99),
                ("modele-b", "brut@example.fr"): ModelResponseError(
                    "pas json", raw="{oops"
                ),
            }
        )
        stats = self.run_phase(chat)
        row = self.rows()["1"]
        self.assertEqual(row["decision"], "UNSURE")
        self.assertEqual(row["conf_b"], 0)
        self.assertEqual(row["raw_b"], "{oops")
        self.assertEqual(stats.errors, 1)

    def test_dry_run_writes_nothing(self):
        insert_message(self.conn, 1, from_addr="a@example.fr")
        chat = FakeChat(
            {
                ("modele-a", "a@example.fr"): reply("NOT_IMPORTANT", 99),
                ("modele-b", "a@example.fr"): reply("NOT_IMPORTANT", 99),
            }
        )
        stats = self.run_phase(chat, args=self.dry)
        self.assertEqual(stats.rows, 1)
        self.assertIsNone(self.rows()["1"]["decision"])
        self.assertIsNone(get_meta(self.conn, "classify_digests"))

    def test_limit_caps_messages_per_run(self):
        for msgid in range(1, 6):
            insert_message(
                self.conn, msgid, from_addr="a@example.fr", threadid=str(msgid)
            )
        cfg = make_config(
            state_dir=self.root,
            limits={"scan": 0, "classify": 2, "apply": 0, "purge": 10},
        )
        chat = FakeChat(
            {
                ("modele-a", "a@example.fr"): reply("NOT_IMPORTANT", 99),
                ("modele-b", "a@example.fr"): reply("NOT_IMPORTANT", 99),
            }
        )
        stats = self.run_phase(chat, cfg=cfg)
        self.assertEqual(stats.rows, 2)
        self.assertEqual(sum(1 for row in self.rows().values() if row["decision"]), 2)

    def test_resume_skips_already_decided(self):
        insert_message(self.conn, 1, from_addr="a@example.fr")
        first = FakeChat(
            {
                ("modele-a", "a@example.fr"): reply("NOT_IMPORTANT", 99),
                ("modele-b", "a@example.fr"): reply("NOT_IMPORTANT", 99),
            }
        )
        self.run_phase(first)
        second = FakeChat({})
        stats = self.run_phase(second)
        self.assertEqual(second.calls, [])
        self.assertEqual(stats.rows, 0)

    def test_uses_retained_threshold_and_pins_digests(self):
        insert_message(self.conn, 1, from_addr="a@example.fr")
        set_meta(self.conn, "eval_threshold", 75)
        chat = FakeChat(
            {
                ("modele-a", "a@example.fr"): reply("NOT_IMPORTANT", 80),
                ("modele-b", "a@example.fr"): reply("NOT_IMPORTANT", 80),
            }
        )
        stats = self.run_phase(chat)
        self.assertEqual(stats.threshold, 75)
        self.assertEqual(self.rows()["1"]["decision"], "NOT_IMPORTANT")
        self.assertEqual(
            json.loads(get_meta(self.conn, "classify_digests")), self.digests
        )

    def test_recompute_decisions_from_raw(self):
        raw_a = json.dumps({"decision": "NOT_IMPORTANT", "confidence": 80})
        raw_b = json.dumps({"decision": "NOT_IMPORTANT", "confidence": 82})
        insert_message(
            self.conn,
            1,
            from_addr="a@example.fr",
            decision="UNSURE",
            raw_a=raw_a,
            raw_b=raw_b,
        )
        insert_message(
            self.conn,
            2,
            from_addr="a@example.fr",
            decision="NOT_IMPORTANT",
            action="quarantine",
            raw_a=raw_a,
            raw_b=raw_b,
        )
        self.assertEqual(recompute_decisions(self.conn, 85), 0)
        row = self.conn.execute(
            "SELECT decision FROM messages WHERE msgid = '1'"
        ).fetchone()
        self.assertEqual(row[0], "UNSURE")
        self.assertEqual(recompute_decisions(self.conn, 75), 1)
        row = self.conn.execute(
            "SELECT decision FROM messages WHERE msgid = '1'"
        ).fetchone()
        self.assertEqual(row[0], "NOT_IMPORTANT")
        row = self.conn.execute(
            "SELECT decision FROM messages WHERE msgid = '2'"
        ).fetchone()
        self.assertEqual(row[0], "NOT_IMPORTANT")


class SamplePhaseTest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = Path(self.tmp.name)
        self.conn = connect(self.root / "state.db")
        self.addCleanup(self.conn.close)
        migrate(self.conn)
        self.cfg = make_config(state_dir=self.root)

    def seed_db(self):
        insert_message(
            self.conn,
            "admin1",
            from_addr="service@impots.gouv.fr",
            protected=1,
            protected_by="defaults",
        )
        insert_message(self.conn, "pdf1", from_addr="facture@boutique.fr", has_pdf=1)
        insert_message(self.conn, "thread1", from_addr="ami@example.net", threadid="77")
        insert_message(
            self.conn, "thread2", from_addr="autre@example.net", threadid="77"
        )
        insert_message(self.conn, "rare1", from_addr="rare@example.fr")
        for index in range(8):
            insert_message(self.conn, f"freq{index}", from_addr="news@example.com")
        for index in range(3):
            insert_message(self.conn, f"other{index}", from_addr="moyen@example.org")

    def test_sample_is_stratified_and_deterministic(self):
        self.seed_db()
        first = build_sample(self.conn, 12, seed=7)
        second = build_sample(self.conn, 12, seed=7)
        self.assertEqual(
            [row["msgid"] for row in first], [row["msgid"] for row in second]
        )
        self.assertEqual(len(first), 12)
        self.assertEqual({row["stratum"] for row in first}, set(SAMPLE_STRATA))

    def test_sample_redistributes_when_pool_small(self):
        insert_message(self.conn, 1, from_addr="a@example.fr")
        insert_message(self.conn, 2, from_addr="b@example.fr")
        self.assertEqual(len(build_sample(self.conn, 10, seed=1)), 2)

    def test_run_sample_writes_labelable_csv(self):
        self.seed_db()
        out = self.root / "eval.csv"
        argv = parse_args(["sample", "--n", "12", "--out", str(out), "--seed", "3"])
        self.assertEqual(run_sample(self.cfg, argv, self.conn), 0)
        with open(out, newline="", encoding="utf-8") as handle:
            reader = csv.DictReader(handle)
            self.assertEqual(reader.fieldnames, list(CSV_COLUMNS))
            rows = list(reader)
        self.assertEqual(len(rows), 12)
        self.assertTrue(all(row["label"] == "" for row in rows))
        self.assertTrue(all(row["stratum"] in SAMPLE_STRATA for row in rows))

    def test_sample_dry_run_writes_no_file(self):
        self.seed_db()
        out = self.root / "eval.csv"
        argv = parse_args(
            ["sample", "--n", "5", "--out", str(out), "--seed", "3", "--dry-run"]
        )
        run_sample(self.cfg, argv, self.conn)
        self.assertFalse(out.exists())

    def test_sample_relative_out_goes_to_state_dir(self):
        self.seed_db()
        argv = parse_args(["sample", "--n", "5", "--out", "eval.csv", "--seed", "3"])
        run_sample(self.cfg, argv, self.conn)
        self.assertTrue((self.root / "eval.csv").exists())


class EvalPhaseTest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = Path(self.tmp.name)
        self.conn = connect(self.root / "state.db")
        self.addCleanup(self.conn.close)
        migrate(self.conn)
        self.cfg = make_config(state_dir=self.root)
        self.csv = self.root / "eval.csv"
        self.digests = {"modele-a": "sha256:aaa", "modele-b": "sha256:bbb"}

    def run_phase(self, chat, *, argv=None):
        return run_eval(
            self.cfg,
            argv or parse_args(["eval", "--csv", str(self.csv)]),
            self.conn,
            chat=chat,
            digests=self.digests,
            now=1,
        )

    def test_criterion_fails_when_both_models_miss_important(self):
        write_eval_csv(
            self.csv,
            [
                {
                    "msgid": "1",
                    "from_addr": "ami@example.fr",
                    "subject": "Perso",
                    "label": "important",
                },
                {
                    "msgid": "2",
                    "from_addr": "promo@example.fr",
                    "subject": "Soldes",
                    "label": "not_important",
                },
            ],
        )
        chat = FakeChat(
            {
                ("modele-a", "ami@example.fr"): reply("NOT_IMPORTANT", 100),
                ("modele-b", "ami@example.fr"): reply("NOT_IMPORTANT", 100),
                ("modele-a", "promo@example.fr"): reply("NOT_IMPORTANT", 100),
                ("modele-b", "promo@example.fr"): reply("NOT_IMPORTANT", 100),
            }
        )
        stats = self.run_phase(chat)
        self.assertFalse(stats.accepted)
        self.assertEqual(len(stats.missing_important), 1)
        self.assertEqual(stats.retained, self.cfg.confidence)
        record = load_eval_record(self.conn)
        self.assertFalse(record["accepted"])
        self.assertEqual(record["threshold"], self.cfg.confidence)
        self.assertEqual(load_eval_digests(self.conn), self.digests)

    def test_retained_threshold_maximizes_quarantine_without_miss(self):
        write_eval_csv(
            self.csv,
            [
                {
                    "msgid": "1",
                    "from_addr": "ami@example.fr",
                    "subject": "Perso",
                    "label": "important",
                },
                {
                    "msgid": "2",
                    "from_addr": "promo@example.fr",
                    "subject": "Soldes",
                    "label": "not_important",
                },
            ],
        )
        chat = FakeChat(
            {
                ("modele-a", "ami@example.fr"): reply("NOT_IMPORTANT", 60),
                ("modele-b", "ami@example.fr"): reply("NOT_IMPORTANT", 65),
                ("modele-a", "promo@example.fr"): reply("NOT_IMPORTANT", 95),
                ("modele-b", "promo@example.fr"): reply("NOT_IMPORTANT", 95),
            }
        )
        stats = self.run_phase(chat)
        self.assertTrue(stats.accepted)
        self.assertEqual(stats.retained, 95)
        self.assertEqual(set(stats.matrix), set(SWEEP_THRESHOLDS))
        self.assertEqual(stats.matrix[95].tn, 1)
        self.assertEqual(stats.matrix[95].fn, 0)
        self.assertEqual(stats.matrix[90].fn, 0)
        record = load_eval_record(self.conn)
        self.assertTrue(record["accepted"])
        self.assertEqual(load_eval_digests(self.conn), self.digests)
        self.assertEqual(retained_threshold(self.conn, 90), 95)

    def test_unlabeled_rows_are_ignored(self):
        write_eval_csv(
            self.csv,
            [
                {
                    "msgid": "1",
                    "from_addr": "promo@example.fr",
                    "subject": "Soldes",
                    "label": "not_important",
                },
                {
                    "msgid": "2",
                    "from_addr": "vide@example.fr",
                    "subject": "Rien",
                    "label": "",
                },
            ],
        )
        chat = FakeChat(
            {
                ("modele-a", "promo@example.fr"): reply("NOT_IMPORTANT", 99),
                ("modele-b", "promo@example.fr"): reply("NOT_IMPORTANT", 99),
            }
        )
        stats = self.run_phase(chat)
        self.assertEqual(stats.labeled, 1)
        self.assertEqual([sender for _, sender in chat.calls], ["promo@example.fr"] * 2)

    def test_protected_rows_are_not_sent_to_models(self):
        write_eval_csv(
            self.csv,
            [
                {
                    "msgid": "1",
                    "from_addr": "impots.gouv.fr",
                    "subject": "Avis d'imposition",
                    "protected_by": "defaults",
                    "label": "important",
                },
                {
                    "msgid": "2",
                    "from_addr": "promo@example.fr",
                    "subject": "Soldes",
                    "label": "not_important",
                },
            ],
        )
        chat = FakeChat(
            {
                ("modele-a", "promo@example.fr"): reply("NOT_IMPORTANT", 99),
                ("modele-b", "promo@example.fr"): reply("NOT_IMPORTANT", 99),
            }
        )
        stats = self.run_phase(chat)
        self.assertEqual(stats.protected, 1)
        self.assertEqual({sender for _, sender in chat.calls}, {"promo@example.fr"})
        self.assertTrue(stats.accepted)
        self.assertEqual(stats.missing_important, [])
        record = load_eval_record(self.conn)
        self.assertEqual(record["protected"], 1)

    def test_unknown_label_rejected(self):
        write_eval_csv(
            self.csv,
            [
                {
                    "msgid": "1",
                    "from_addr": "a@example.fr",
                    "subject": "x",
                    "label": "peut-etre",
                }
            ],
        )
        with self.assertRaises(GmailCleanupError):
            self.run_phase(FakeChat({}))

    def test_no_labeled_row_rejected(self):
        write_eval_csv(
            self.csv,
            [{"msgid": "1", "from_addr": "a@example.fr", "subject": "x", "label": ""}],
        )
        with self.assertRaises(GmailCleanupError):
            self.run_phase(FakeChat({}))

    def test_relative_csv_resolved_in_state_dir(self):
        write_eval_csv(
            self.root / "eval.csv",
            [
                {
                    "msgid": "1",
                    "from_addr": "promo@example.fr",
                    "subject": "Soldes",
                    "label": "not_important",
                }
            ],
        )
        chat = FakeChat(
            {
                ("modele-a", "promo@example.fr"): reply("NOT_IMPORTANT", 99),
                ("modele-b", "promo@example.fr"): reply("NOT_IMPORTANT", 99),
            }
        )
        argv = parse_args(["eval", "--csv", "eval.csv"])
        stats = self.run_phase(chat, argv=argv)
        self.assertEqual(stats.labeled, 1)
        self.assertTrue(stats.accepted)

    def test_dry_run_records_nothing(self):
        write_eval_csv(
            self.csv,
            [
                {
                    "msgid": "1",
                    "from_addr": "promo@example.fr",
                    "subject": "Soldes",
                    "label": "not_important",
                }
            ],
        )
        chat = FakeChat(
            {
                ("modele-a", "promo@example.fr"): reply("NOT_IMPORTANT", 99),
                ("modele-b", "promo@example.fr"): reply("NOT_IMPORTANT", 99),
            }
        )
        argv = parse_args(["eval", "--csv", str(self.csv), "--dry-run"])
        stats = self.run_phase(chat, argv=argv)
        self.assertTrue(stats.accepted)
        self.assertIsNone(get_meta(self.conn, "eval_at"))
        self.assertIsNone(get_meta(self.conn, "eval_digests"))

    def test_accepted_eval_recomputes_stored_decisions(self):
        raw_a = json.dumps({"decision": "NOT_IMPORTANT", "confidence": 95})
        raw_b = json.dumps({"decision": "NOT_IMPORTANT", "confidence": 95})
        insert_message(self.conn, "zz", decision="UNSURE", raw_a=raw_a, raw_b=raw_b)
        write_eval_csv(
            self.csv,
            [
                {
                    "msgid": "1",
                    "from_addr": "promo@example.fr",
                    "subject": "Soldes",
                    "label": "not_important",
                }
            ],
        )
        chat = FakeChat(
            {
                ("modele-a", "promo@example.fr"): reply("NOT_IMPORTANT", 95),
                ("modele-b", "promo@example.fr"): reply("NOT_IMPORTANT", 95),
            }
        )
        stats = self.run_phase(chat)
        self.assertTrue(stats.accepted)
        self.assertEqual(stats.recomputed, 1)
        row = self.conn.execute(
            "SELECT decision FROM messages WHERE msgid = 'zz'"
        ).fetchone()
        self.assertEqual(row[0], "NOT_IMPORTANT")


class ApplyPhaseTest(unittest.TestCase):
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
        self.args = parse_args(["--host", "hyper", "apply"])
        self.dry = parse_args(["--host", "hyper", "apply", "--dry-run"])

    def candidate(self, msgid, *, uid=None, decision="NOT_IMPORTANT", **overrides):
        insert_message(
            self.conn,
            msgid,
            uid=int(uid if uid is not None else staged_uid(msgid)),
            decision=decision,
            **overrides,
        )

    def run_phase(self, client, *, args=None, cfg=None):
        return run_apply(
            cfg or self.cfg, args or self.args, self.conn, client, now=1000
        )

    def action(self, msgid):
        return self.conn.execute(
            "SELECT action, action_at FROM messages WHERE msgid = ?", (str(msgid),)
        ).fetchone()

    def test_quarantines_with_label_then_inbox_exit(self):
        self.candidate("1001", uid=1)
        message = make_message(1, msgid="1001", labels=("\\Inbox",))
        client = make_client(all_messages=[message])
        stats = self.run_phase(client)
        self.assertEqual((stats.candidates, stats.quarantined, stats.skipped), (1, 1, 0))
        self.assertEqual(
            [
                (int(uid), operation, parse_label_list(argument))
                for uid, operation, argument in client.store_calls()
            ],
            [
                (1, "+X-GM-LABELS", "Test/Quarantine"),
                (1, "-X-GM-LABELS", "\\Inbox"),
            ],
        )
        self.assertEqual(
            client.mailboxes[ALL_TOKEN].messages[0]["labels"], ("Test/Quarantine",)
        )
        row = self.action("1001")
        self.assertEqual(row["action"], "quarantine")
        self.assertEqual(row["action_at"], 1000)

    def test_uidvalidity_mismatch_skips_without_action(self):
        self.candidate("1001", uid=1, uidvalidity=41)
        client = make_client(
            all_messages=[make_message(1, msgid="1001", labels=("\\Inbox",))]
        )
        stats = self.run_phase(client)
        self.assertEqual(stats.quarantined, 0)
        self.assertEqual(stats.reasons, {"uidvalidity": 1})
        self.assertEqual(client.store_calls(), [])
        self.assertIsNone(self.action("1001")["action"])

    def test_ambiguous_or_missing_msgid_skips(self):
        self.candidate("1001", uid=1)
        self.candidate("1002", uid=2)
        client = make_client(
            all_messages=[
                make_message(1, msgid="9999", labels=("\\Inbox",)),
                make_message(2, msgid="1002", labels=("\\Inbox",)),
                make_message(3, msgid="1002", labels=("\\Inbox",)),
            ]
        )
        stats = self.run_phase(client)
        self.assertEqual(stats.quarantined, 0)
        self.assertEqual(stats.reasons, {"introuvable": 1, "multiple": 1})
        self.assertEqual(client.store_calls(), [])

    def test_recheck_protects_whitelisted_and_labeled(self):
        self.candidate("1001", uid=1, from_addr="service@impots.gouv.fr")
        self.candidate("1002", uid=2)
        client = make_client(
            all_messages=[
                make_message(
                    1,
                    msgid="1001",
                    from_addr="service@impots.gouv.fr",
                    labels=("\\Inbox",),
                ),
                make_message(2, msgid="1002", labels=("\\Inbox", "\\Important")),
            ]
        )
        stats = self.run_phase(client)
        self.assertEqual(stats.quarantined, 0)
        self.assertEqual(
            stats.reasons, {"protégé:defaults": 1, "protégé:important": 1}
        )
        self.assertEqual(client.store_calls(), [])

    def test_category_quarantines_even_important_decision(self):
        cfg = make_config(
            state_dir=self.root,
            whitelist_dir=self.root / "whitelist.d",
            nix_whitelist_path=self.root / "whitelist.json",
            delete_categories=("promotions",),
        )
        self.candidate("1001", uid=1, decision="IMPORTANT", gmail_category="promotions")
        self.candidate("1002", uid=2, decision="IMPORTANT")
        client = make_client(
            all_messages=[
                make_message(1, msgid="1001", labels=("\\Inbox",)),
                make_message(2, msgid="1002", labels=("\\Inbox",)),
            ]
        )
        stats = self.run_phase(client, cfg=cfg)
        self.assertEqual(stats.candidates, 1)
        self.assertEqual(stats.quarantined, 1)
        self.assertEqual(self.action("1001")["action"], "quarantine")
        self.assertIsNone(self.action("1002")["action"])

    def test_category_protection_still_wins(self):
        cfg = make_config(
            state_dir=self.root,
            whitelist_dir=self.root / "whitelist.d",
            nix_whitelist_path=self.root / "whitelist.json",
            delete_categories=("promotions",),
        )
        self.candidate("1001", uid=1, decision="IMPORTANT", gmail_category="promotions")
        client = make_client(
            all_messages=[
                make_message(1, msgid="1001", labels=("\\Inbox", "\\Important")),
            ]
        )
        stats = self.run_phase(client, cfg=cfg)
        self.assertEqual(stats.quarantined, 0)
        self.assertEqual(stats.reasons, {"protégé:important": 1})

    def test_dry_run_makes_no_change(self):
        self.candidate("1001", uid=1)
        message = make_message(1, msgid="1001", labels=("\\Inbox",))
        client = make_client(all_messages=[message])
        stats = self.run_phase(client, args=self.dry)
        self.assertTrue(stats.dry_run)
        self.assertEqual(stats.quarantined, 1)
        self.assertEqual(client.store_calls(), [])
        self.assertTrue(client.readonly)
        self.assertEqual(
            client.mailboxes[ALL_TOKEN].messages[0]["labels"], ("\\Inbox",)
        )
        self.assertIsNone(self.action("1001")["action"])

    def test_post_action_verification_failure_is_not_recorded(self):
        self.candidate("1001", uid=1)
        client = make_client(
            all_messages=[make_message(1, msgid="1001", labels=("\\Inbox",))]
        )
        client.store_mutates = False
        stats = self.run_phase(client)
        self.assertEqual(stats.quarantined, 0)
        self.assertEqual(stats.errors, 1)
        self.assertIsNone(self.action("1001")["action"])

    def test_limit_then_resume_does_not_duplicate(self):
        for uid, msgid in ((1, "1001"), (2, "1002"), (3, "1003")):
            self.candidate(msgid, uid=uid)
        cfg = make_config(
            state_dir=self.root,
            limits={"scan": 0, "classify": 10, "apply": 2, "purge": 10},
        )
        client = make_client(
            all_messages=[
                make_message(1, msgid="1001", labels=("\\Inbox",)),
                make_message(2, msgid="1002", labels=("\\Inbox",)),
                make_message(3, msgid="1003", labels=("\\Inbox",)),
            ]
        )
        first = self.run_phase(client, cfg=cfg)
        self.assertEqual((first.candidates, first.quarantined), (2, 2))
        second = self.run_phase(client, cfg=cfg)
        self.assertEqual((second.candidates, second.quarantined), (1, 1))
        for uid in (1, 2, 3):
            self.assertEqual(len(client.store_calls(uid=uid)), 2)
        count = self.conn.execute(
            "SELECT COUNT(*) FROM messages WHERE action = 'quarantine'"
        ).fetchone()[0]
        self.assertEqual(count, 3)

    def test_interruption_is_resumable_without_duplicate(self):
        self.candidate("1001", uid=1)
        self.candidate("1002", uid=2)
        client = make_client(
            all_messages=[
                make_message(1, msgid="1001", labels=("\\Inbox",)),
                make_message(2, msgid="1002", labels=("\\Inbox",)),
            ]
        )
        client.raise_on_store_uid = 2
        with self.assertRaises(StopRequested):
            self.run_phase(client)
        self.assertEqual(self.action("1001")["action"], "quarantine")
        self.assertIsNone(self.action("1002")["action"])
        client.raise_on_store_uid = None
        stats = self.run_phase(client)
        self.assertEqual((stats.candidates, stats.quarantined), (1, 1))
        self.assertEqual(len(client.store_calls(uid=1)), 2)
        self.assertEqual(self.action("1002")["action"], "quarantine")

    def test_force_msgid_bypasses_decision_but_not_protections(self):
        self.candidate("1001", uid=1)
        self.candidate("1002", uid=2, decision="UNSURE")
        self.candidate(
            "1003", uid=3, decision="UNSURE", protected=1, protected_by="defaults"
        )
        client = make_client(
            all_messages=[
                make_message(1, msgid="1001", labels=("\\Inbox",)),
                make_message(2, msgid="1002", labels=("\\Inbox",)),
                make_message(3, msgid="1003", labels=("\\Inbox",)),
            ]
        )
        args = parse_args(["--host", "hyper", "apply", "--force-msgid", "1002"])
        stats = self.run_phase(client, args=args)
        self.assertEqual((stats.candidates, stats.quarantined), (1, 1))
        self.assertEqual(
            [
                (int(uid), operation, parse_label_list(argument))
                for uid, operation, argument in client.store_calls()
            ],
            [
                (2, "+X-GM-LABELS", "Test/Quarantine"),
                (2, "-X-GM-LABELS", "\\Inbox"),
            ],
        )
        self.assertIsNone(self.action("1001")["action"])
        self.assertEqual(self.action("1002")["action"], "quarantine")
        self.assertIsNone(self.action("1003")["action"])

    def test_force_msgid_ignores_already_quarantined(self):
        self.candidate("1001", uid=1, action="quarantine", action_at=1)
        client = make_client(
            all_messages=[make_message(1, msgid="1001", labels=("Test/Quarantine",))]
        )
        args = parse_args(["--host", "hyper", "apply", "--force-msgid", "1001"])
        stats = self.run_phase(client, args=args)
        self.assertEqual(stats.candidates, 0)
        self.assertEqual(client.store_calls(), [])

    def test_non_ascii_label_refused(self):
        self.candidate("1001", uid=1)
        cfg = make_config(state_dir=self.root, label="AI-cleanup/Quarantäne")
        client = make_client(
            all_messages=[make_message(1, msgid="1001", labels=("\\Inbox",))]
        )
        with self.assertRaises(ConfigError):
            self.run_phase(client, cfg=cfg)
        self.assertEqual(client.calls, [])

    def test_candidates_require_not_important_decision(self):
        self.candidate("1001", uid=1)
        self.candidate("1002", uid=2, decision="UNSURE")
        self.candidate("1003", uid=3, decision="NOT_IMPORTANT", protected=1)
        client = make_client(
            all_messages=[
                make_message(1, msgid="1001", labels=("\\Inbox",)),
                make_message(2, msgid="1002", labels=("\\Inbox",)),
                make_message(3, msgid="1003", labels=("\\Inbox",)),
            ]
        )
        stats = self.run_phase(client)
        self.assertEqual((stats.candidates, stats.quarantined), (1, 1))
        self.assertEqual(len(client.store_calls(uid=1)), 2)
        self.assertIsNone(self.action("1002")["action"])
        self.assertIsNone(self.action("1003")["action"])


class ArchiveTest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = Path(self.tmp.name)
        self.cfg = make_config(
            state_dir=self.root,
            archive_dir=self.root / "archive",
        )
        self.raw = (
            b"From: promo@example.com\r\n"
            b"Subject: Soldes\r\n"
            b"\r\n"
            b"Corps du message.\r\n"
        )

    def selected_client(self, messages):
        client = make_client(all_messages=messages)
        client.select(ALL_TOKEN, readonly=True)
        return client

    def test_archive_path_is_msgid_based_and_safe(self):
        self.assertEqual(
            archive_path(self.cfg, "12345"),
            self.root / "archive" / "12345.eml.gz",
        )
        for bad in ("../escape", "12/34", "abc", ""):
            with self.subTest(msgid=bad):
                with self.assertRaises(ArchiveError):
                    archive_path(self.cfg, bad)

    def test_archive_roundtrip_and_verification(self):
        result = archive_message(self.cfg, "12345", self.raw)
        self.assertTrue(result.created)
        self.assertEqual(result.size, len(self.raw))
        self.assertEqual(result.path, self.root / "archive" / "12345.eml.gz")
        self.assertEqual(read_archive(result.path), self.raw)
        self.assertTrue(verify_archive(result.path, self.raw))
        self.assertTrue(verify_archive(result.path))
        self.assertEqual(check_archive(self.cfg, "12345"), result.path)

    def test_conforme_archive_is_never_rewritten(self):
        first = archive_message(self.cfg, "1", self.raw)
        with mock.patch.object(gmail_cleanup, "write_archive") as writer:
            second = archive_message(self.cfg, "1", self.raw)
        writer.assert_not_called()
        self.assertFalse(second.created)
        self.assertEqual(second.path, first.path)
        self.assertEqual(read_archive(second.path), self.raw)

    def test_missing_archive_refused(self):
        with self.assertRaises(ArchiveError):
            check_archive(self.cfg, "404")

    def test_truncated_archive_refused_and_left_untouched(self):
        path = archive_path(self.cfg, "1")
        write_archive(path, self.raw)
        truncated = path.read_bytes()[: len(path.read_bytes()) // 2]
        path.write_bytes(truncated)
        self.assertFalse(verify_archive(path))
        with self.assertRaises(ArchiveError):
            check_archive(self.cfg, "1")
        with self.assertRaises(ArchiveError):
            archive_message(self.cfg, "1", self.raw)
        self.assertEqual(path.read_bytes(), truncated)

    def test_archive_of_another_message_refused(self):
        path = archive_path(self.cfg, "1")
        write_archive(path, b"un autre message\r\n")
        with self.assertRaises(ArchiveError):
            archive_message(self.cfg, "1", self.raw)
        self.assertEqual(read_archive(path), b"un autre message\r\n")

    def test_write_is_atomic_and_leaves_no_partial_file(self):
        result = archive_message(self.cfg, "1", self.raw)
        leftovers = sorted(
            entry.name
            for entry in result.path.parent.iterdir()
            if entry.name != result.path.name
        )
        self.assertEqual(leftovers, [])

    def test_write_failure_is_archive_error(self):
        with mock.patch.object(
            gmail_cleanup.gzip, "GzipFile", side_effect=OSError("disque plein")
        ):
            with self.assertRaises(ArchiveError):
                archive_message(self.cfg, "1", self.raw)
        self.assertFalse(archive_path(self.cfg, "1").exists())

    def test_fetch_raw_message_uses_body_peek(self):
        client = self.selected_client([make_message(7, msgid="77", raw=self.raw)])
        self.assertEqual(fetch_raw_message(client, 7), self.raw)
        fetches = [
            args
            for _, command, args in client.calls
            if command == "FETCH" and "BODY.PEEK[]" in args[1]
        ]
        self.assertEqual(len(fetches), 1)
        self.assertEqual(client.store_calls(), [])

    def test_archive_for_purge_archives_readonly_message(self):
        client = self.selected_client([make_message(7, msgid="77", raw=self.raw)])
        err = io.StringIO()
        with contextlib.redirect_stderr(err):
            path = archive_for_purge(self.cfg, client, "77", 7)
        self.assertEqual(path, archive_path(self.cfg, "77"))
        self.assertEqual(read_archive(path), self.raw)
        self.assertEqual(err.getvalue(), "")
        self.assertEqual(client.store_calls(), [])

    def test_archive_for_purge_refuses_missing_message(self):
        client = self.selected_client([])
        err = io.StringIO()
        with contextlib.redirect_stderr(err):
            self.assertIsNone(archive_for_purge(self.cfg, client, "77", 7))
        self.assertIn("refusé", err.getvalue())
        self.assertFalse(archive_path(self.cfg, "77").exists())

    def test_archive_for_purge_refuses_incomplete_archive(self):
        path = archive_path(self.cfg, "77")
        path.parent.mkdir(parents=True)
        path.write_bytes(b"archive tronquee")
        client = self.selected_client([make_message(7, msgid="77", raw=self.raw)])
        err = io.StringIO()
        with contextlib.redirect_stderr(err):
            self.assertIsNone(archive_for_purge(self.cfg, client, "77", 7))
        self.assertIn("refusé", err.getvalue())
        self.assertEqual(path.read_bytes(), b"archive tronquee")


class PurgePhaseTest(unittest.TestCase):
    NOW = 1_000_000_000

    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = Path(self.tmp.name)
        self.conn = connect(self.root / "state.db")
        self.addCleanup(self.conn.close)
        migrate(self.conn)
        self.cfg = self.config()
        self.args = parse_args(["--host", "hyper", "purge"])
        self.dry = parse_args(["--host", "hyper", "purge", "--dry-run"])

    def config(self, **overrides):
        return make_config(
            state_dir=self.root,
            whitelist_dir=self.root / "whitelist.d",
            nix_whitelist_path=self.root / "whitelist.json",
            archive_dir=self.root / "archive",
            **overrides,
        )

    def candidate(self, msgid, *, uid=None, action_at=1, **overrides):
        insert_message(
            self.conn,
            msgid,
            uid=int(uid if uid is not None else staged_uid(msgid)),
            action="quarantine",
            action_at=action_at,
            **overrides,
        )

    def run_phase(self, client, *, args=None, cfg=None):
        return run_purge(
            cfg or self.cfg,
            args or self.args,
            self.conn,
            client,
            now=self.NOW,
        )

    def purged_at(self, msgid):
        row = self.conn.execute(
            "SELECT purged_at FROM messages WHERE msgid = ?", (str(msgid),)
        ).fetchone()
        return row["purged_at"] if row is not None else None

    def test_candidates_exclude_rescued_purged_and_recent(self):
        self.candidate("1001", uid=1, action_at=1)
        self.candidate("1002", uid=2, action_at=1, rescued=1)
        self.candidate("1003", uid=3, action_at=1, purged_at=999)
        self.candidate("1004", uid=4, action_at=self.NOW - 3600)
        candidates = load_purge_candidates(
            self.conn, delay_days=7, now=self.NOW
        )
        self.assertEqual([candidate.msgid for candidate in candidates], ["1001"])

    def test_purges_after_delay_with_trash_label_only(self):
        self.candidate("1001", uid=1)
        message = make_message(1, msgid="1001", labels=("Test/Quarantine",))
        client = make_client(all_messages=[message])
        stats = self.run_phase(client)
        self.assertEqual(
            (stats.candidates, stats.purged, stats.rescued, stats.errors),
            (1, 1, 0, 0),
        )
        self.assertEqual(
            [
                (int(uid), operation, parse_label_list(argument))
                for uid, operation, argument in client.store_calls()
            ],
            [(1, "+X-GM-LABELS", "\\Trash")],
        )
        self.assertEqual(client.mailboxes[ALL_TOKEN].messages, [])
        self.assertEqual(len(client.mailboxes[TRASH_TOKEN].messages), 1)
        self.assertEqual(read_archive(archive_path(self.cfg, "1001")), message["raw"])
        row = self.conn.execute(
            "SELECT action, purged_at FROM messages WHERE msgid = '1001'"
        ).fetchone()
        self.assertEqual(row["action"], PURGE_ACTION)
        self.assertEqual(row["purged_at"], self.NOW)

    def test_delay_blocks_recent_quarantine(self):
        self.candidate("1001", uid=1, action_at=self.NOW - 3600)
        client = make_client(
            all_messages=[make_message(1, msgid="1001", labels=("Test/Quarantine",))]
        )
        stats = self.run_phase(client)
        self.assertEqual(stats.candidates, 0)
        self.assertEqual(client.store_calls(), [])
        self.assertIsNone(self.purged_at("1001"))

    def test_purge_delay_zero_allows_fresh_quarantine(self):
        self.candidate("1001", uid=1, action_at=self.NOW)
        client = make_client(
            all_messages=[make_message(1, msgid="1001", labels=("Test/Quarantine",))]
        )
        stats = self.run_phase(client, cfg=self.config(purge_delay_days=0))
        self.assertEqual((stats.candidates, stats.purged), (1, 1))
        self.assertEqual(self.purged_at("1001"), self.NOW)

    def test_label_removed_marks_rescued_and_never_purges(self):
        self.candidate("1001", uid=1)
        client = make_client(
            all_messages=[make_message(1, msgid="1001", labels=("\\Inbox",))]
        )
        stats = self.run_phase(client)
        self.assertEqual((stats.purged, stats.rescued), (0, 1))
        self.assertEqual(client.store_calls(), [])
        row = self.conn.execute(
            "SELECT action, rescued, purged_at FROM messages WHERE msgid = '1001'"
        ).fetchone()
        self.assertEqual(row["rescued"], 1)
        self.assertEqual(row["action"], "quarantine")
        self.assertIsNone(row["purged_at"])
        self.assertEqual(self.run_phase(client).candidates, 0)

    def test_adoption_of_labeled_orphan_resets_delay(self):
        message = make_message(7, msgid="7007", labels=("Test/Quarantine",))
        client = make_client(all_messages=[message])
        stats = self.run_phase(client, cfg=self.config(purge_delay_days=0))
        self.assertEqual((stats.adopted, stats.purged), (1, 0))
        self.assertEqual(client.store_calls(), [])
        row = self.conn.execute(
            "SELECT action, action_at, rescued FROM messages WHERE msgid = '7007'"
        ).fetchone()
        self.assertEqual(row["action"], "quarantine")
        self.assertEqual(row["action_at"], self.NOW)
        self.assertEqual(row["rescued"], 0)

    def test_adoption_dry_run_inserts_nothing(self):
        client = make_client(
            all_messages=[make_message(7, msgid="7007", labels=("Test/Quarantine",))]
        )
        stats = self.run_phase(client, args=self.dry)
        self.assertEqual(stats.adopted, 1)
        self.assertEqual(client.store_calls(), [])
        count = self.conn.execute("SELECT COUNT(*) FROM messages").fetchone()[0]
        self.assertEqual(count, 0)

    def test_truncated_archive_blocks_purge(self):
        self.candidate("1001", uid=1)
        path = archive_path(self.cfg, "1001")
        path.parent.mkdir(parents=True)
        path.write_bytes(b"archive tronquee")
        client = make_client(
            all_messages=[make_message(1, msgid="1001", labels=("Test/Quarantine",))]
        )
        stats = self.run_phase(client)
        self.assertEqual((stats.purged, stats.errors), (0, 1))
        self.assertEqual(client.store_calls(), [])
        self.assertIsNone(self.purged_at("1001"))
        self.assertEqual(path.read_bytes(), b"archive tronquee")

    def test_post_action_verification_failure_is_not_recorded(self):
        self.candidate("1001", uid=1)
        client = make_client(
            all_messages=[make_message(1, msgid="1001", labels=("Test/Quarantine",))]
        )
        client.store_mutates = False
        stats = self.run_phase(client)
        self.assertEqual((stats.purged, stats.errors), (0, 1))
        self.assertIsNone(self.purged_at("1001"))

    def test_uidvalidity_mismatch_skips(self):
        self.candidate("1001", uid=1, uidvalidity=41)
        client = make_client(
            all_messages=[make_message(1, msgid="1001", labels=("Test/Quarantine",))]
        )
        stats = self.run_phase(client)
        self.assertEqual(stats.reasons, {"uidvalidity": 1})
        self.assertEqual(client.store_calls(), [])

    def test_multiple_matches_skip(self):
        self.candidate("1001", uid=1)
        client = make_client(
            all_messages=[
                make_message(1, msgid="1001", labels=("Test/Quarantine",)),
                make_message(2, msgid="1001", labels=("Test/Quarantine",)),
            ]
        )
        stats = self.run_phase(client)
        self.assertEqual(stats.reasons, {"multiple": 1})
        self.assertEqual(client.store_calls(), [])

    def test_already_in_trash_is_recorded_without_store(self):
        self.candidate("1001", uid=1)
        message = make_message(1, msgid="1001", labels=("Test/Quarantine", "\\Trash"))
        client = make_client(trash_messages=[message])
        write_archive(archive_path(self.cfg, "1001"), message["raw"])
        stats = self.run_phase(client)
        self.assertEqual((stats.purged, stats.errors), (1, 0))
        self.assertEqual(client.store_calls(), [])
        self.assertEqual(self.purged_at("1001"), self.NOW)

    def test_limit_then_resume_does_not_duplicate(self):
        for uid, msgid in ((1, "1001"), (2, "1002"), (3, "1003")):
            self.candidate(msgid, uid=uid, action_at=uid)
        cfg = self.config(limits={"scan": 0, "classify": 10, "apply": 0, "purge": 2})
        client = make_client(
            all_messages=[
                make_message(1, msgid="1001", labels=("Test/Quarantine",)),
                make_message(2, msgid="1002", labels=("Test/Quarantine",)),
                make_message(3, msgid="1003", labels=("Test/Quarantine",)),
            ]
        )
        first = self.run_phase(client, cfg=cfg)
        self.assertEqual((first.candidates, first.purged), (2, 2))
        second = self.run_phase(client, cfg=cfg)
        self.assertEqual((second.candidates, second.purged), (1, 1))
        for uid in (1, 2, 3):
            self.assertEqual(len(client.store_calls(uid=uid)), 1)
        count = self.conn.execute(
            "SELECT COUNT(*) FROM messages WHERE purged_at IS NOT NULL"
        ).fetchone()[0]
        self.assertEqual(count, 3)

    def test_dry_run_makes_no_change(self):
        self.candidate("1001", uid=1)
        message = make_message(1, msgid="1001", labels=("Test/Quarantine",))
        client = make_client(all_messages=[message])
        stats = self.run_phase(client, args=self.dry)
        self.assertTrue(stats.dry_run)
        self.assertEqual(stats.purged, 1)
        self.assertEqual(client.store_calls(), [])
        self.assertTrue(client.readonly)
        self.assertEqual(
            client.mailboxes[ALL_TOKEN].messages[0]["labels"], ("Test/Quarantine",)
        )
        self.assertIsNone(self.purged_at("1001"))
        self.assertFalse(archive_path(self.cfg, "1001").exists())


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
                "GMAIL_CLEANUP_ARCHIVE_DIR": str(Path(self.tmp.name) / "archive"),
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

    def test_rescue_stub_returns_zero(self):
        code, out, _ = self._run(["rescue", "--query", "x", "--dry-run"])
        self.assertEqual(code, 0)
        self.assertIn("phase rescue", out)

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
        self._patch_imap(make_client())
        code, out, _ = self._run(["apply", "--dry-run"])
        self.assertEqual(code, 0)
        self.assertIn("aucun candidat", out)

    def test_apply_on_hyper_requires_accepted_eval(self):
        code, _, err = self._run(["apply"])
        self.assertEqual(code, 75)
        self.assertIn("aucune évaluation", err)

    def test_apply_real_run_quarantines_with_accepted_eval(self):
        conn = open_db(load_config(parse_args(["status"])))
        self.addCleanup(conn.close)
        insert_message(conn, "1001", uid=1, decision="NOT_IMPORTANT")
        digests = {"qwen3:8b": "sha256:qwen8", "gemma3:4b": "sha256:gemma4"}
        set_meta(conn, "eval_digests", json.dumps(digests))
        set_meta(conn, "eval_acceptance", json.dumps({"accepted": True}))
        client = make_client(
            all_messages=[make_message(1, msgid="1001", labels=("\\Inbox",))]
        )
        self._patch_imap(client)
        patcher = mock.patch.object(
            gmail_cleanup, "fetch_model_digests", return_value=digests
        )
        patcher.start()
        self.addCleanup(patcher.stop)
        code, out, _ = self._run(["apply"])
        self.assertEqual(code, 0)
        self.assertIn("mis en quarantaine", out)
        row = conn.execute(
            "SELECT action FROM messages WHERE msgid = '1001'"
        ).fetchone()
        self.assertEqual(row["action"], "quarantine")

    def test_purge_refused_on_readonly_host(self):
        os.environ["GMAIL_CLEANUP_HOST"] = "m4"
        code, _, err = self._run(["purge"])
        self.assertEqual(code, 1)
        self.assertIn("lecture seule", err)

    def test_purge_on_hyper_requires_accepted_eval(self):
        code, _, err = self._run(["purge"])
        self.assertEqual(code, 75)
        self.assertIn("aucune évaluation", err)

    def test_purge_real_run_moves_to_trash_with_accepted_eval(self):
        conn = open_db(load_config(parse_args(["status"])))
        self.addCleanup(conn.close)
        insert_message(conn, "1001", uid=1, action="quarantine", action_at=1)
        digests = {"qwen3:8b": "sha256:qwen8", "gemma3:4b": "sha256:gemma4"}
        set_meta(conn, "eval_digests", json.dumps(digests))
        set_meta(conn, "eval_acceptance", json.dumps({"accepted": True}))
        client = make_client(
            all_messages=[
                make_message(
                    1, msgid="1001", labels=(gmail_cleanup.DEFAULT_LABEL,)
                )
            ]
        )
        self._patch_imap(client)
        patcher = mock.patch.object(
            gmail_cleanup, "fetch_model_digests", return_value=digests
        )
        patcher.start()
        self.addCleanup(patcher.stop)
        code, out, _ = self._run(["purge", "--purge-delay", "0"])
        self.assertEqual(code, 0)
        self.assertIn("envoyé dans \\Trash", out)
        row = conn.execute(
            "SELECT action, purged_at FROM messages WHERE msgid = '1001'"
        ).fetchone()
        self.assertEqual(row["action"], PURGE_ACTION)
        self.assertIsNotNone(row["purged_at"])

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
