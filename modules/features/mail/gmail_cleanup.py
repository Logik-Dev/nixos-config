#!/usr/bin/env python3
"""gmail-cleanup — nettoyage reprenable de la boîte Gmail logikdevfr@gmail.com.

Squelette du CLI : surface argparse complète, état SQLite (schéma + migrations),
configuration par hôte, verrou `flock` et arrêt propre sur SIGINT/SIGTERM. Les
phases (`scan`, `classify`, `apply`, `purge`, `sample`, `eval`, `rescue`) sont
des stubs ; elles seront remplies par les étapes suivantes sans changer cette
entrée (`run`) ni la config.

Usage :
    gmail-cleanup status
    gmail-cleanup scan --dry-run --limit 20
    gmail-cleanup classify --limit 500
    gmail-cleanup purge --purge-delay 0
"""

from __future__ import annotations

import argparse
import dataclasses
import fcntl
import os
import signal
import sqlite3
import sys
from pathlib import Path

PROG = "gmail-cleanup"

DEFAULT_ACCOUNT = "logikdevfr@gmail.com"
DEFAULT_SECRET = "/run/agenix/gmail-app-password"
DEFAULT_LABEL = "AI-cleanup/Quarantine"
DEFAULT_CONFIDENCE = 90
DEFAULT_MIN_AGE_DAYS = 365
DEFAULT_PURGE_DELAY_DAYS = 7

# Incrémenter à chaque nouvelle entrée de MIGRATIONS.
SCHEMA_VERSION = 1

MIGRATIONS = [
    """
CREATE TABLE messages (
  msgid         TEXT PRIMARY KEY,
  threadid      TEXT,
  uid           INTEGER,
  uidvalidity   INTEGER,
  internaldate  INTEGER,
  from_addr     TEXT,
  from_name     TEXT,
  subject       TEXT,
  size          INTEGER,
  labels        TEXT,
  has_pdf       INTEGER NOT NULL DEFAULT 0,
  protected     INTEGER NOT NULL DEFAULT 0,
  protected_by  TEXT,
  decision      TEXT,
  conf_a        INTEGER,
  conf_b        INTEGER,
  model_a       TEXT,
  model_b       TEXT,
  raw_a         TEXT,
  raw_b         TEXT,
  category      TEXT,
  reason        TEXT,
  action        TEXT,
  action_at     INTEGER,
  purged_at     INTEGER,
  rescued       INTEGER NOT NULL DEFAULT 0,
  first_seen    INTEGER,
  last_checked  INTEGER
);
CREATE INDEX idx_messages_action ON messages(action);
CREATE INDEX idx_messages_decision ON messages(decision);
CREATE INDEX idx_messages_from ON messages(from_addr);

CREATE TABLE sent_threads (
  threadid     TEXT PRIMARY KEY,
  refreshed_at INTEGER
);

CREATE TABLE meta (
  key   TEXT PRIMARY KEY,
  value TEXT
);
""",
]

# Limite par run (0 = illimité) ; `--limit` la surcharge ponctuellement.
HOST_PROFILES = {
    "hyper": {
        "state_dir": "/var/lib/gmail-cleanup",
        "whitelist_dir": "/var/lib/gmail-cleanup/whitelist.d",
        "archive_dir": "/mnt/storage/gmail-archive",
        "ollama_url": "http://127.0.0.1:11434",
        "models": ("qwen3:8b", "gemma3:4b"),
        "can_mutate": True,
        "limits": {"scan": 0, "classify": 1000, "apply": 0, "purge": 200},
    },
    "m4": {
        "state_dir": "~/.local/state/gmail-cleanup",
        "whitelist_dir": "~/.config/gmail-cleanup/whitelist.d",
        "archive_dir": "~/.local/state/gmail-cleanup/archive",
        "ollama_url": "http://100.76.159.66:11434",
        "models": ("qwen3:14b", "gemma3:4b"),
        "can_mutate": False,
        "limits": {"scan": 0, "classify": 1000, "apply": 0, "purge": 200},
    },
}

# hyper est le seul mutateur de la boîte ; m4 reste en lecture seule.
MUTATING_COMMANDS = {"apply", "purge"}
# Commandes qui écrivent l'état local (ou Gmail) : un seul run à la fois.
LOCKED_COMMANDS = {"scan", "classify", "apply", "purge", "rescue"}
# Commandes servies par une phase ; elles reçoivent une connexion migrée.
PHASE_COMMANDS = {"scan", "classify", "apply", "purge", "sample", "eval", "rescue"}


class GmailCleanupError(Exception):
    """Erreur attendue : message propre, sortie code 1."""


class ConfigError(GmailCleanupError):
    """Configuration invalide (hôte inconnu, variable d'env illisible)."""


class StateError(GmailCleanupError):
    """État SQLite incohérent (migration impossible, version future)."""


class LockError(GmailCleanupError):
    """Un autre run tient déjà le verrou."""


class StopRequested(Exception):
    """SIGINT/SIGTERM reçu : arrêt propre, reprise possible au prochain run."""


@dataclasses.dataclass(frozen=True)
class Config:
    host: str
    account: str
    state_dir: Path
    secret_path: Path
    whitelist_dir: Path
    archive_dir: Path
    ollama_url: str
    models: tuple[str, ...]
    label: str
    confidence: int
    min_age_days: int
    purge_delay_days: int
    limits: dict[str, int]
    can_mutate: bool

    @property
    def db_path(self) -> Path:
        return self.state_dir / "state.db"

    @property
    def lock_path(self) -> Path:
        return self.state_dir / "state.lock"

    def limit_for(self, command: str) -> int:
        return self.limits.get(command, 0)


def log(message: str) -> None:
    print(f"[{PROG}] {message}", flush=True)


def log_error(message: str) -> None:
    print(f"[{PROG}] erreur: {message}", file=sys.stderr, flush=True)


# ---------------------------------------------------------------------------
# Configuration
# ---------------------------------------------------------------------------


def detect_host(env: dict | None = None, platform: str | None = None) -> str:
    """Profil d'hôte : `GMAIL_CLEANUP_HOST`, sinon m4 sur darwin et hyper ailleurs."""
    env = os.environ if env is None else env
    override = env.get("GMAIL_CLEANUP_HOST")
    if override:
        return override
    platform = sys.platform if platform is None else platform
    return "m4" if platform == "darwin" else "hyper"


def _expand_path(value: str) -> Path:
    return Path(os.path.expanduser(os.path.expandvars(str(value))))


def _env_override(env: dict, name: str, caster, current):
    raw = env.get(name)
    if raw is None or raw == "":
        return current
    try:
        return caster(raw)
    except ValueError as exc:
        raise ConfigError(f"{name}={raw!r} invalide: {exc}") from exc


def load_config(args: argparse.Namespace, env: dict | None = None, platform: str | None = None) -> Config:
    """Fusionne profil d'hôte, variables d'environnement et options CLI."""
    env = os.environ if env is None else env
    host = args.host or detect_host(env, platform)
    profile = HOST_PROFILES.get(host)
    if profile is None:
        known = ", ".join(sorted(HOST_PROFILES))
        raise ConfigError(f"hôte inconnu {host!r} (hôtes connus: {known})")

    limits = dict(profile["limits"])
    for command in limits:
        limits[command] = _env_override(
            env, f"GMAIL_CLEANUP_{command.upper()}_LIMIT", int, limits[command]
        )
    if args.limit is not None:
        if args.command not in limits:
            raise ConfigError(f"--limit ne s'applique pas à la commande {args.command}")
        limits[args.command] = args.limit

    raw_models = env.get("GMAIL_CLEANUP_MODELS")
    if raw_models:
        models = tuple(m.strip() for m in raw_models.split(",") if m.strip())
        if not models:
            raise ConfigError("GMAIL_CLEANUP_MODELS ne doit pas être vide")
    else:
        models = tuple(profile["models"])

    purge_delay = _env_override(
        env, "GMAIL_CLEANUP_PURGE_DELAY_DAYS", int, DEFAULT_PURGE_DELAY_DAYS
    )
    if args.purge_delay is not None:
        purge_delay = args.purge_delay

    state_dir = args.state_dir or _env_override(
        env, "GMAIL_CLEANUP_STATE_DIR", str, profile["state_dir"]
    )

    return Config(
        host=host,
        account=_env_override(env, "GMAIL_CLEANUP_ACCOUNT", str, DEFAULT_ACCOUNT),
        state_dir=_expand_path(state_dir),
        secret_path=_expand_path(_env_override(env, "GMAIL_CLEANUP_SECRET", str, DEFAULT_SECRET)),
        whitelist_dir=_expand_path(
            _env_override(env, "GMAIL_CLEANUP_WHITELIST_DIR", str, profile["whitelist_dir"])
        ),
        archive_dir=_expand_path(
            _env_override(env, "GMAIL_CLEANUP_ARCHIVE_DIR", str, profile["archive_dir"])
        ),
        ollama_url=_env_override(env, "GMAIL_CLEANUP_OLLAMA_URL", str, profile["ollama_url"]),
        models=models,
        label=_env_override(env, "GMAIL_CLEANUP_LABEL", str, DEFAULT_LABEL),
        confidence=_env_override(env, "GMAIL_CLEANUP_CONFIDENCE", int, DEFAULT_CONFIDENCE),
        min_age_days=_env_override(env, "GMAIL_CLEANUP_MIN_AGE_DAYS", int, DEFAULT_MIN_AGE_DAYS),
        purge_delay_days=purge_delay,
        limits=limits,
        can_mutate=bool(profile["can_mutate"]),
    )


# ---------------------------------------------------------------------------
# État SQLite
# ---------------------------------------------------------------------------


def connect(db_path: Path) -> sqlite3.Connection:
    """Ouvre (et crée au besoin) la base d'état ; le dossier parent est créé."""
    db_path = Path(db_path)
    db_path.parent.mkdir(parents=True, exist_ok=True)
    conn = sqlite3.connect(str(db_path))
    conn.row_factory = sqlite3.Row
    conn.execute("PRAGMA journal_mode=WAL")
    conn.execute("PRAGMA busy_timeout=5000")
    conn.execute("PRAGMA foreign_keys=ON")
    return conn


def connect_readonly(db_path: Path) -> sqlite3.Connection:
    conn = sqlite3.connect(f"file:{Path(db_path)}?mode=ro", uri=True)
    conn.row_factory = sqlite3.Row
    return conn


def migrate(conn: sqlite3.Connection) -> int:
    """Applique les migrations manquantes ; renvoie la version atteinte."""
    current = conn.execute("PRAGMA user_version").fetchone()[0]
    if current > SCHEMA_VERSION:
        raise StateError(
            f"base en version {current} > schéma connu {SCHEMA_VERSION} (CLI trop ancien ?)"
        )
    for target in range(current, SCHEMA_VERSION):
        script = f"BEGIN;\n{MIGRATIONS[target]}\nPRAGMA user_version = {target + 1};\nCOMMIT;"
        try:
            conn.executescript(script)
        except sqlite3.Error as exc:
            conn.rollback()
            raise StateError(f"migration {target + 1} échouée: {exc}") from exc
    return conn.execute("PRAGMA user_version").fetchone()[0]


def open_db(cfg: Config) -> sqlite3.Connection:
    conn = connect(cfg.db_path)
    migrate(conn)
    return conn


def get_meta(conn: sqlite3.Connection, key: str, default: str | None = None) -> str | None:
    row = conn.execute("SELECT value FROM meta WHERE key = ?", (key,)).fetchone()
    return row["value"] if row is not None else default


def set_meta(conn: sqlite3.Connection, key: str, value) -> None:
    with conn:
        conn.execute(
            "INSERT INTO meta(key, value) VALUES(?, ?) "
            "ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            (key, str(value)),
        )


# ---------------------------------------------------------------------------
# Verrou et signaux
# ---------------------------------------------------------------------------


class FileLock:
    """Verrou exclusif non bloquant sur `state_dir/state.lock`."""

    def __init__(self, path: Path):
        self.path = Path(path)
        self._file = None

    def __enter__(self) -> FileLock:
        self.path.parent.mkdir(parents=True, exist_ok=True)
        self._file = open(self.path, "a+", encoding="utf-8")
        try:
            fcntl.flock(self._file.fileno(), fcntl.LOCK_EX | fcntl.LOCK_NB)
        except OSError as exc:
            self._file.close()
            self._file = None
            raise LockError(f"un autre run tient déjà le verrou {self.path}") from exc
        self._file.seek(0)
        self._file.truncate()
        self._file.write(f"{os.getpid()}\n")
        self._file.flush()
        return self

    def __exit__(self, *exc_info) -> None:
        if self._file is not None:
            fcntl.flock(self._file.fileno(), fcntl.LOCK_UN)
            self._file.close()
            self._file = None


def request_stop(signum, frame) -> None:
    """Handler SIGINT/SIGTERM : interrompt la phase pour un arrêt reprenable."""
    raise StopRequested(f"signal {signum}")


def install_signal_handlers() -> None:
    signal.signal(signal.SIGINT, request_stop)
    signal.signal(signal.SIGTERM, request_stop)


def reset_signal_handlers() -> None:
    signal.signal(signal.SIGINT, signal.default_int_handler)
    signal.signal(signal.SIGTERM, signal.SIG_DFL)


# ---------------------------------------------------------------------------
# Phases (stubs de cette étape)
# ---------------------------------------------------------------------------


def _not_implemented(name: str, cfg: Config, args: argparse.Namespace) -> int:
    mode = " (dry-run)" if args.dry_run else ""
    log(f"phase {name}{mode}: squelette en place, implémentation à l'étape suivante")
    return 0


def phase_scan(cfg: Config, args: argparse.Namespace, conn: sqlite3.Connection) -> int:
    return _not_implemented("scan", cfg, args)


def phase_classify(cfg: Config, args: argparse.Namespace, conn: sqlite3.Connection) -> int:
    return _not_implemented("classify", cfg, args)


def phase_apply(cfg: Config, args: argparse.Namespace, conn: sqlite3.Connection) -> int:
    return _not_implemented("apply", cfg, args)


def phase_purge(cfg: Config, args: argparse.Namespace, conn: sqlite3.Connection) -> int:
    return _not_implemented("purge", cfg, args)


def phase_sample(cfg: Config, args: argparse.Namespace, conn: sqlite3.Connection) -> int:
    return _not_implemented("sample", cfg, args)


def phase_eval(cfg: Config, args: argparse.Namespace, conn: sqlite3.Connection) -> int:
    return _not_implemented("eval", cfg, args)


def phase_rescue(cfg: Config, args: argparse.Namespace, conn: sqlite3.Connection) -> int:
    return _not_implemented("rescue", cfg, args)


def cmd_status(cfg: Config, args: argparse.Namespace) -> int:
    print(f"hôte         : {cfg.host}")
    print(f"compte       : {cfg.account}")
    print(f"state dir    : {cfg.state_dir}")
    print(f"lecture seule: {'non' if cfg.can_mutate else 'oui'}")
    print(f"modèles      : {', '.join(cfg.models)} (confiance ≥ {cfg.confidence})")
    print(
        f"limites      : classify {cfg.limit_for('classify')}, purge {cfg.limit_for('purge')}, "
        f"purge delay {cfg.purge_delay_days} j"
    )
    if not cfg.db_path.exists():
        print("base         : absente (aucun run enregistré)")
        return 0
    try:
        conn = connect_readonly(cfg.db_path)
        try:
            total = conn.execute("SELECT COUNT(*) FROM messages").fetchone()[0]
            protected = conn.execute(
                "SELECT COUNT(*) FROM messages WHERE protected = 1"
            ).fetchone()[0]
            pending = conn.execute(
                "SELECT COUNT(*) FROM messages WHERE protected = 0 AND decision IS NULL"
            ).fetchone()[0]
            print(f"messages     : {total} (protégés {protected}, à classer {pending})")
            for row in conn.execute(
                "SELECT COALESCE(action, '(aucune)') AS a, COUNT(*) AS n "
                "FROM messages GROUP BY a ORDER BY n DESC"
            ):
                print(f"  action {row['a']:12s}: {row['n']}")
            for row in conn.execute(
                "SELECT COALESCE(protected_by, '(?)') AS p, COUNT(*) AS n "
                "FROM messages WHERE protected = 1 GROUP BY p ORDER BY n DESC"
            ):
                print(f"  protégé par {row['p']:12s}: {row['n']}")
            last_scan = get_meta(conn, "last_scan")
            if last_scan:
                print(f"dernier scan : {last_scan}")
        finally:
            conn.close()
    except sqlite3.Error as exc:
        log_error(f"lecture de la base impossible: {exc}")
        return 1
    return 0


def cmd_whitelist(cfg: Config, args: argparse.Namespace) -> int:
    return _not_implemented(f"whitelist {args.whitelist_command}", cfg, args)


def dispatch(cfg: Config, args: argparse.Namespace, conn: sqlite3.Connection | None = None) -> int:
    if args.command == "status":
        return cmd_status(cfg, args)
    if args.command == "whitelist":
        return cmd_whitelist(cfg, args)
    handler = globals().get(f"phase_{args.command}")
    if handler is None:
        raise ConfigError(f"commande inconnue: {args.command}")
    return handler(cfg, args, conn)


def _run_phase(cfg: Config, args: argparse.Namespace) -> int:
    """Ouvre la base migrée (sous verrou si la phase écrit) puis dispatch."""
    conn = open_db(cfg)
    try:
        return dispatch(cfg, args, conn)
    finally:
        conn.close()


# ---------------------------------------------------------------------------
# CLI
# ---------------------------------------------------------------------------


def _add_common_arguments(parser: argparse.ArgumentParser, suppress_defaults: bool = False) -> None:
    """Options partagées entre la racine et chaque sous-commande.

    Les sous-commandes utilisent `SUPPRESS` : une option placée avant la
    sous-commande n'est pas écrasée par le défaut de celle-ci.
    """
    default = argparse.SUPPRESS if suppress_defaults else None
    parser.add_argument(
        "--host",
        default=default,
        metavar="HOST",
        help="profil d'hôte (hyper|m4) ; défaut : détection par plateforme",
    )
    parser.add_argument(
        "--state-dir",
        default=default,
        metavar="DIR",
        help="répertoire d'état (state.db, verrou) ; défaut selon l'hôte",
    )
    parser.add_argument(
        "--dry-run",
        action="store_true",
        default=argparse.SUPPRESS if suppress_defaults else False,
        help="ne rien écrire (ni Gmail ni état), simuler la phase",
    )
    parser.add_argument(
        "--limit",
        type=int,
        default=default,
        metavar="N",
        help="plafond de messages traités par run (0 = illimité)",
    )
    parser.add_argument(
        "--purge-delay",
        type=int,
        default=default,
        metavar="JOURS",
        help="délai de quarantaine avant purge ; défaut selon l'hôte (7 j)",
    )
    parser.add_argument(
        "--force-msgid",
        default=default,
        metavar="X-GM-MSGID",
        help="cible un message précis (réservé aux tests)",
    )


def build_parser() -> argparse.ArgumentParser:
    common = argparse.ArgumentParser(add_help=False)
    _add_common_arguments(common, suppress_defaults=True)

    parser = argparse.ArgumentParser(prog=PROG, description=__doc__)
    _add_common_arguments(parser)
    sub = parser.add_subparsers(dest="command", metavar="COMMANDE", required=True)

    sub.add_parser("scan", parents=[common], help="recense les messages > 1 an (lecture seule)")
    sub.add_parser("classify", parents=[common], help="classe les candidats via Ollama")
    sub.add_parser("apply", parents=[common], help="met en quarantaine les NOT_IMPORTANT confirmés")
    sub.add_parser("purge", parents=[common], help="envoie les quarantainés vers la corbeille")
    sub.add_parser("status", parents=[common], help="affiche l'état local")

    sample = sub.add_parser("sample", parents=[common], help="échantillonne des messages pour l'éval")
    sample.add_argument("--n", type=int, default=150, help="taille de l'échantillon (défaut : 150)")
    sample.add_argument("--out", default="eval.csv", metavar="CSV", help="fichier de sortie")

    evaluate = sub.add_parser("eval", parents=[common], help="évalue les verdicts contre un CSV labellisé")
    evaluate.add_argument("--csv", default="eval.csv", metavar="CSV", help="CSV labellisé")

    rescue = sub.add_parser("rescue", parents=[common], help="ressort des messages par recherche Gmail")
    rescue.add_argument("--query", required=True, metavar="QUERY", help="recherche Gmail à rescuer")

    whitelist = sub.add_parser("whitelist", parents=[common], help="gère la whitelist runtime")
    wsub = whitelist.add_subparsers(dest="whitelist_command", metavar="ACTION", required=True)
    wsub.add_parser("list", parents=[common], help="liste les couches et entrées actives")
    wadd = wsub.add_parser("add", parents=[common], help="ajoute une entrée à whitelist.d")
    kind = wadd.add_mutually_exclusive_group(required=True)
    kind.add_argument("--domain", metavar="DOMAIN", help="protéger un domaine (et sous-domaines)")
    kind.add_argument("--sender", metavar="ADDR", help="protéger une adresse exacte")
    kind.add_argument("--regex", metavar="MOTIF", help="protéger selon un motif")
    wtest = wsub.add_parser("test", parents=[common], help="teste un .eml contre la whitelist")
    wtest.add_argument("file", metavar="EML", help="fichier .eml à tester")

    return parser


def parse_args(argv: list[str] | None = None) -> argparse.Namespace:
    return build_parser().parse_args(argv)


def run(argv: list[str] | None = None) -> int:
    install_signal_handlers()
    try:
        args = parse_args(argv)
        cfg = load_config(args)
        if args.command in MUTATING_COMMANDS and not cfg.can_mutate and not args.dry_run:
            log_error(
                f"hôte {cfg.host} en lecture seule : {args.command} refusé "
                "(utiliser --dry-run pour simuler)"
            )
            return 1
        if args.command in PHASE_COMMANDS:
            if args.command in LOCKED_COMMANDS:
                with FileLock(cfg.lock_path):
                    return _run_phase(cfg, args)
            return _run_phase(cfg, args)
        return dispatch(cfg, args)
    except StopRequested as exc:
        reason = exc.args[0] if exc.args else "signal"
        log(f"arrêt demandé ({reason}) — reprise possible au prochain run")
        return 130
    except KeyboardInterrupt:
        log("arrêt demandé (SIGINT) — reprise possible au prochain run")
        return 130
    except GmailCleanupError as exc:
        log_error(str(exc))
        return 1


def main() -> None:
    sys.exit(run())


if __name__ == "__main__":
    main()
