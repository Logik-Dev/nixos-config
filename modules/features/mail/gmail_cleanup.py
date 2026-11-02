#!/usr/bin/env python3
"""gmail-cleanup — nettoyage reprenable de la boîte Gmail logikdevfr@gmail.com.

Surface argparse complète, état SQLite (schéma + migrations), configuration par
hôte, verrou `flock` et arrêt propre sur SIGINT/SIGTERM. La phase `scan` est
implémentée : connexion IMAP en lecture seule, passe Sent et registre
d'expéditeurs, protections déterministes (labels, fils envoyés, whitelist),
reprise par curseur, budget d'octets et estimation de volume. Le classifieur
`classify` interroge Ollama (`/api/chat`, JSON strict, température 0) en deux
passes groupées par modèle et décide par expéditeur agrégé ; les digests des
modèles sont épinglés dans `meta` et toute mutation est refusée tant qu'une
nouvelle `eval` n'a pas validé le couple de modèles. `sample` produit un
échantillon stratifié labellisable (`eval.csv`) et `eval` affiche matrice de
confusion + balayage de seuil, avec le critère d'acceptation « 0 `important`
classé NOT_IMPORTANT par les deux modèles au seuil retenu ». `apply` met en
quarantaine les candidats (`+X-GM-LABELS` puis sortie d'`\\Inbox`) après
re-vérification anti-TOCTOU de l'`UIDVALIDITY`, de l'UID (re-résolution par
`X-GM-MSGID`) et des protections, vérification post-action par re-fetch, une
transaction SQLite par message et reprise idempotente après `^C`. La couche
d'archive préalable à la purge est en place (`archive_for_purge`) : le message
complet est relu en lecture seule (`BODY.PEEK[]`), compressé en `.eml.gz` de
façon atomique et idempotente, puis vérifié ; une archive absente ou incomplète
fait refuser la purge. `purge` envoie les quarantainés vers la corbeille Gmail
après le délai configuré : label système `\Trash` par `UID STORE` (jamais
`COPY` ni `EXPUNGE`), label de quarantaine retiré → `rescued`, messages
labellisés hors base adoptés avec délai relancé, puis vérification « présent
dans `\Trash`, absent d'`\All` » sous peine de ne rien enregistrer. La phase
`rescue` reste un stub ; elle sera remplie par une étape suivante sans changer
cette entrée (`run`) ni la config.

Usage :
    gmail-cleanup status
    gmail-cleanup scan --dry-run --limit 20
    gmail-cleanup classify --limit 500
    gmail-cleanup apply --dry-run --limit 20
    gmail-cleanup purge --purge-delay 0
"""

from __future__ import annotations

import argparse
import csv
import dataclasses
import email
import email.header
import email.utils
import fcntl
import fnmatch
import functools
import gzip
import html
import imaplib
import json
import os
import random
import re
import signal
import sqlite3
import ssl
import sys
import time
import urllib.error
import urllib.request
import zlib
from pathlib import Path

PROG = "gmail-cleanup"

DEFAULT_ACCOUNT = "logikdevfr@gmail.com"
DEFAULT_SECRET = "/run/agenix/gmail-app-password"
DEFAULT_LABEL = "AI-cleanup/Quarantine"
DEFAULT_CONFIDENCE = 90
DEFAULT_MIN_AGE_DAYS = 365
DEFAULT_PURGE_DELAY_DAYS = 7
# Catégories Gmail (onglets) valides pour GMAIL_CLEANUP_DELETE_CATEGORIES ;
# les messages qui en relèvent sont mis en quarantaine sans passer par Ollama.
GMAIL_CATEGORIES = ("personal", "social", "promotions", "updates", "forums")
# Budget d'octets lus par run de `scan` (0 = illimité). Les en-têtes et
# BODYSTRUCTURE pèsent peu : 512 Mio couvrent de très grosses boîtes.
DEFAULT_SCAN_BUDGET_BYTES = 512 * 1024 * 1024

# Classifieur Ollama : un appel par expéditeur, bornes de prompt et de réponse.
MODEL_TIMEOUT_SECONDS = 300
MODEL_MAX_SUBJECTS = 12
MODEL_SUBJECT_MAX_CHARS = 160
MODEL_CATEGORY_MAX_CHARS = 60
MODEL_REASON_MAX_CHARS = 400
VERDICTS = ("IMPORTANT", "NOT_IMPORTANT", "UNSURE")
CLASSIFY_DECISIONS = VERDICTS

# Balayage de seuil de l'éval (pas de 5) ; le seuil retenu est celui qui
# garantit 0 important manqué tout en quarantinant le plus de not_important.
SWEEP_THRESHOLDS = tuple(range(50, 101, 5))

# Échantillon stratifié : poids relatifs, priorités dans l'ordre de déclaration.
SAMPLE_STRATA = ("admin", "pdf", "thread", "rare_sender", "frequent_sender", "other")
SAMPLE_WEIGHTS = {
    "admin": 10,
    "pdf": 15,
    "thread": 10,
    "rare_sender": 30,
    "frequent_sender": 10,
    "other": 25,
}
RARE_SENDER_MAX_MESSAGES = 2
FREQUENT_SENDER_MIN_MESSAGES = 8
CSV_COLUMNS = (
    "msgid",
    "from_addr",
    "from_name",
    "subject",
    "date",
    "has_pdf",
    "protected_by",
    "stratum",
    "label",
)
EVAL_LABEL_ALIASES = {
    "important": "important",
    "1": "important",
    "oui": "important",
    "not_important": "not_important",
    "non_important": "not_important",
    "pas_important": "not_important",
    "0": "not_important",
    "non": "not_important",
    "unsure": "unsure",
    "?": "unsure",
    "doute": "unsure",
}

# Couche 1 de la whitelist : défauts embarqués (premier match protège).
# Les domaines à joker (`*.gouv.fr`, `*.ac-*.fr`) matchent aussi la base sans
# sous-domaine ; une entrée sans joker protège ses sous-domaines.
DEFAULT_WHITELIST = {
    "domains": (
        "*.gouv.fr",
        "impots.gouv.fr",
        "ameli.fr",
        "urssaf.fr",
        "service-public.fr",
        "*.ac-*.fr",
        "mutuelle-generale.fr",
        "cnp.fr",
        "cnp-assurances.fr",
        "cnp-assurances.com",
    ),
    "senders": (),
    "patterns": (
        r"mairie|ville|agglom|d[ée]partement|r[ée]gion|scolarit[ée]|[ée]cole"
        r"|coll[èe]ge|lyc[ée]e|universit[ée]|mutuelle\s*g[ée]n[ée]rale|\bcnp\b",
    ),
}

# Incrémenter à chaque nouvelle entrée de MIGRATIONS.
SCHEMA_VERSION = 3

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
    """
CREATE TABLE protected_senders (
  addr         TEXT PRIMARY KEY,
  protected_by TEXT NOT NULL,
  refreshed_at INTEGER
);
CREATE INDEX idx_protected_senders_layer ON protected_senders(protected_by);
""",
    # v3 : catégorie Gmail du message (promotions/social/updates…), détectée au
    # scan via l'opérateur `category:` — absente de X-GM-LABELS côté IMAP.
    """
ALTER TABLE messages ADD COLUMN gmail_category TEXT;
""",
]

# Limite par run (0 = illimité) ; `--limit` la surcharge ponctuellement.
HOST_PROFILES = {
    "hyper": {
        "state_dir": "/var/lib/gmail-cleanup",
        "whitelist_dir": "/var/lib/gmail-cleanup/whitelist.d",
        "nix_whitelist": "/etc/gmail-cleanup/whitelist.json",
        "archive_dir": "/mnt/storage/gmail-archive",
        "ollama_url": "http://127.0.0.1:11434",
        "models": ("qwen3:8b", "gemma3:4b"),
        "can_mutate": True,
        "limits": {"scan": 0, "classify": 1000, "apply": 0, "purge": 200},
    },
    "m4": {
        "state_dir": "~/.local/state/gmail-cleanup",
        "whitelist_dir": "~/.config/gmail-cleanup/whitelist.d",
        "nix_whitelist": "~/.config/gmail-cleanup/whitelist.json",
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


class MutationBlocked(GmailCleanupError):
    """Mutation refusée par la gate d'évaluation (état attendu, code 75).

    Ce n'est pas une panne : les timers doivent continuer à tourner et la
    condition est exposée par une métrique dédiée plutôt que par un échec
    d'unité qui resterait `failed` jusqu'au lendemain.
    """


class ConfigError(GmailCleanupError):
    """Configuration invalide (hôte inconnu, variable d'env illisible)."""


class StateError(GmailCleanupError):
    """État SQLite incohérent (migration impossible, version future)."""


class LockError(GmailCleanupError):
    """Un autre run tient déjà le verrou."""


class StopRequested(Exception):
    """SIGINT/SIGTERM reçu : arrêt propre, reprise possible au prochain run."""


class ModelError(GmailCleanupError):
    """Appel Ollama impossible ou réponse inexploitable."""


class ModelTransportError(ModelError):
    """Erreur réseau/HTTP : le modèle n'a rien produit (message à retenter)."""


class ModelResponseError(ModelError):
    """Réponse produite mais inexploitable (JSON invalide, verdict absent)."""

    def __init__(self, message: str, raw: str = ""):
        super().__init__(message)
        self.raw = raw


@dataclasses.dataclass(frozen=True)
class Config:
    host: str
    account: str
    state_dir: Path
    secret_path: Path
    whitelist_dir: Path
    nix_whitelist_path: Path
    archive_dir: Path
    ollama_url: str
    models: tuple[str, ...]
    label: str
    confidence: int
    min_age_days: int
    purge_delay_days: int
    protect_pdf: bool
    limits: dict[str, int]
    can_mutate: bool
    scan_budget_bytes: int = DEFAULT_SCAN_BUDGET_BYTES
    delete_categories: tuple[str, ...] = ()

    @property
    def db_path(self) -> Path:
        return self.state_dir / "state.db"

    @property
    def lock_path(self) -> Path:
        return self.state_dir / "state.lock"

    def limit_for(self, command: str) -> int:
        return self.limits.get(command, 0)

    def state_path(self, value) -> Path:
        """Chemin relatif confiné au state dir (eval.csv ne va jamais au dépôt)."""
        path = Path(value)
        return path if path.is_absolute() else self.state_dir / path

    def input_path(self, value) -> Path:
        """Lecture : chemin tel quel s'il existe, sinon dans le state dir."""
        path = Path(value)
        if path.is_absolute() or path.exists():
            return path
        return self.state_dir / path


def log(message: str) -> None:
    print(f"[{PROG}] {message}", flush=True)


def log_error(message: str) -> None:
    print(f"[{PROG}] erreur: {message}", file=sys.stderr, flush=True)


def log_warning(message: str) -> None:
    """État attendu (ex. gate de mutation) : stderr sans le préfixe `erreur:`."""
    print(f"[{PROG}] {message}", file=sys.stderr, flush=True)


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


def _parse_bool(value: str) -> bool:
    normalized = value.strip().lower()
    if normalized in ("1", "true", "oui", "yes", "on"):
        return True
    if normalized in ("0", "false", "non", "no", "off"):
        return False
    raise ValueError(f"booléen attendu (oui/non), reçu {value!r}")


def _parse_categories(env: dict) -> tuple[str, ...]:
    """Catégories Gmail à quarantiner d'office (`promotions,social,updates`)."""
    raw = env.get("GMAIL_CLEANUP_DELETE_CATEGORIES", "")
    categories: list[str] = []
    for token in raw.split(","):
        token = token.strip().lower()
        if not token:
            continue
        if token.startswith("category:"):
            token = token[len("category:") :]
        if token not in GMAIL_CATEGORIES:
            raise ConfigError(
                f"GMAIL_CLEANUP_DELETE_CATEGORIES: catégorie inconnue {token!r} "
                f"(connues: {', '.join(GMAIL_CATEGORIES)})"
            )
        if token not in categories:
            categories.append(token)
    return tuple(categories)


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

    scan_budget = _env_override(
        env, "GMAIL_CLEANUP_SCAN_BUDGET_BYTES", int, DEFAULT_SCAN_BUDGET_BYTES
    )
    max_bytes = getattr(args, "max_bytes", None)
    if max_bytes is not None:
        scan_budget = max_bytes
    if scan_budget < 0:
        raise ConfigError("le budget d'octets de scan doit être ≥ 0")

    return Config(
        host=host,
        account=_env_override(env, "GMAIL_CLEANUP_ACCOUNT", str, DEFAULT_ACCOUNT),
        state_dir=_expand_path(state_dir),
        secret_path=_expand_path(_env_override(env, "GMAIL_CLEANUP_SECRET", str, DEFAULT_SECRET)),
        whitelist_dir=_expand_path(
            _env_override(env, "GMAIL_CLEANUP_WHITELIST_DIR", str, profile["whitelist_dir"])
        ),
        nix_whitelist_path=_expand_path(
            _env_override(env, "GMAIL_CLEANUP_NIX_WHITELIST", str, profile["nix_whitelist"])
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
        protect_pdf=_env_override(env, "GMAIL_CLEANUP_PROTECT_PDF", _parse_bool, True),
        limits=limits,
        can_mutate=bool(profile["can_mutate"]),
        scan_budget_bytes=scan_budget,
        delete_categories=_parse_categories(env),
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
# Whitelist 4 couches (premier match protège)
# ---------------------------------------------------------------------------

# Clés JSON de la couche Nix -> préfixes de ligne de l'overlay runtime.
WHITELIST_KINDS = {
    "domains": "domain",
    "senders": "sender",
    "patterns": "regex",
}

WHITELIST_LAYER_LABELS = {
    "defaults": "défauts embarqués",
    "nix": "nix",
    "overlay": "overlay runtime",
    "pdf": "pièce PDF",
}

_WILDCARD = re.compile(r"[*?]")


@dataclasses.dataclass(frozen=True)
class WhitelistEntry:
    kind: str
    value: str
    layer: str
    source: str


@dataclasses.dataclass(frozen=True)
class WhitelistMatch:
    layer: str
    kind: str
    value: str


@functools.lru_cache(maxsize=512)
def _compile_pattern(value: str) -> re.Pattern:
    return re.compile(value, re.IGNORECASE)


def _domain_matches(domain: str, pattern: str) -> bool:
    pattern = pattern.strip().lower()
    if not pattern:
        return False
    if _WILDCARD.search(pattern):
        if fnmatch.fnmatchcase(domain, pattern):
            return True
        # `*.gouv.fr` protège aussi `gouv.fr` ; `*.ac-*.fr` protège `ac-paris.fr`.
        return pattern.startswith("*.") and fnmatch.fnmatchcase(domain, pattern[2:])
    return domain == pattern or domain.endswith("." + pattern)


@dataclasses.dataclass(frozen=True)
class Whitelist:
    """Entrées ordonnées (défauts, nix, overlay) + couche PDF en dernier."""

    entries: tuple[WhitelistEntry, ...]
    protect_pdf: bool = True

    def __post_init__(self):
        for entry in self.entries:
            if entry.kind == "regex":
                try:
                    _compile_pattern(entry.value)
                except re.error as exc:
                    raise ConfigError(
                        f"motif invalide {entry.value!r} ({entry.source}): {exc}"
                    ) from exc

    def evaluate(
        self,
        *,
        from_addr: str = "",
        from_name: str = "",
        subject: str = "",
        has_pdf: bool = False,
    ) -> WhitelistMatch | None:
        address = (from_addr or "").strip().lower()
        domain = address.rsplit("@", 1)[1] if "@" in address else ""
        haystack = "\n".join((from_name or "", from_addr or "", subject or ""))
        for entry in self.entries:
            if entry.kind == "domain" and domain and _domain_matches(domain, entry.value):
                return WhitelistMatch(entry.layer, entry.kind, entry.value)
            if entry.kind == "sender" and address == entry.value.strip().lower():
                return WhitelistMatch(entry.layer, entry.kind, entry.value)
            if entry.kind == "regex" and _compile_pattern(entry.value).search(haystack):
                return WhitelistMatch(entry.layer, entry.kind, entry.value)
        if has_pdf and self.protect_pdf:
            return WhitelistMatch("pdf", "pdf", PDF_TYPE)
        return None

    def by_layer(self) -> list[tuple[str, tuple[WhitelistEntry, ...]]]:
        return [
            (layer, tuple(e for e in self.entries if e.layer == layer))
            for layer in ("defaults", "nix", "overlay")
        ]


def _make_entry(kind: str, value: str, layer: str, source: str) -> WhitelistEntry | None:
    value = value.strip()
    if not value:
        return None
    if kind == "regex":
        try:
            _compile_pattern(value)
        except re.error as exc:
            raise ConfigError(f"motif invalide {value!r} ({source}): {exc}") from exc
    return WhitelistEntry(kind=kind, value=value, layer=layer, source=source)


def _load_nix_whitelist(path: Path) -> list[WhitelistEntry]:
    """Couche 2 : `whitelist.json` généré par les options Nix (absent = vide)."""
    if not path.exists():
        return []
    try:
        data = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, UnicodeDecodeError, ValueError) as exc:
        raise ConfigError(f"whitelist Nix illisible ({path}): {exc}") from exc
    if not isinstance(data, dict):
        raise ConfigError(f"whitelist Nix invalide ({path}): objet JSON attendu")
    entries = []
    for key, kind in WHITELIST_KINDS.items():
        values = data.get(key, [])
        if not isinstance(values, list) or not all(isinstance(v, str) for v in values):
            raise ConfigError(
                f"whitelist Nix invalide ({path}): {key} doit être une liste de chaînes"
            )
        for value in values:
            entry = _make_entry(kind, value, "nix", str(path))
            if entry is not None:
                entries.append(entry)
    return entries


def _load_overlay_whitelist(directory: Path) -> list[WhitelistEntry]:
    """Couche 3 : `whitelist.d/*.txt`, lignes `domain:` / `sender:` / `regex:`."""
    if not directory.is_dir():
        return []
    entries = []
    for path in sorted(directory.glob("*.txt")):
        try:
            lines = path.read_text(encoding="utf-8", errors="replace").splitlines()
        except OSError as exc:
            raise ConfigError(f"whitelist overlay illisible ({path}): {exc}") from exc
        for number, raw in enumerate(lines, start=1):
            line = raw.strip()
            if not line or line.startswith("#"):
                continue
            prefix, sep, value = line.partition(":")
            kind = prefix.strip().lower()
            if not sep or kind not in WHITELIST_KINDS.values():
                log(f"{path}:{number}: ligne ignorée (préfixe domain:|sender:|regex: attendu)")
                continue
            entry = _make_entry(kind, value, "overlay", f"{path}:{number}")
            if entry is not None:
                entries.append(entry)
    return entries


def load_whitelist(cfg: Config) -> Whitelist:
    entries = [
        WhitelistEntry(kind=kind, value=value, layer="defaults", source="(embarqué)")
        for key, kind in WHITELIST_KINDS.items()
        for value in DEFAULT_WHITELIST[key]
    ]
    entries.extend(_load_nix_whitelist(cfg.nix_whitelist_path))
    entries.extend(_load_overlay_whitelist(cfg.whitelist_dir))
    return Whitelist(tuple(entries), protect_pdf=cfg.protect_pdf)


# ---------------------------------------------------------------------------
# MIME (structure d'abord, puis sélection et décodage)
# ---------------------------------------------------------------------------

TEXT_PLAIN = "text/plain"
TEXT_HTML = "text/html"
PDF_TYPE = "application/pdf"


@dataclasses.dataclass(frozen=True)
class BodyPart:
    path: tuple[int, ...]
    content_type: str
    charset: str
    encoding: str
    attachment: bool


@dataclasses.dataclass(frozen=True)
class MessageFacts:
    from_addr: str
    from_name: str
    subject: str
    body: str
    has_pdf: bool


def decode_header_value(raw) -> str:
    if raw is None:
        return ""
    text = str(raw).strip()
    if not text:
        return ""
    try:
        return str(email.header.make_header(email.header.decode_header(text))).strip()
    except (email.errors.HeaderParseError, ValueError):
        return text


def _is_attachment(part) -> bool:
    return (part.get_content_disposition() or "").lower() == "attachment"


def _iter_leaf_parts(msg, path: tuple[int, ...] = ()):
    """Parcourt la structure MIME ; descend dans les `message/rfc822` imbriqués."""
    content_type = msg.get_content_type().lower()
    if content_type == "message/rfc822":
        # La numérotation IMAP des parties internes reprend le chemin de la
        # partie encapsulante (`2` -> `2.1`, `2.2`), sans niveau intermédiaire.
        payload = msg.get_payload()
        if isinstance(payload, list):
            for child in payload:
                if isinstance(child, email.message.Message):
                    yield from _iter_leaf_parts(child, path)
        return
    if msg.is_multipart():
        for index, child in enumerate(msg.get_payload(), start=1):
            if isinstance(child, email.message.Message):
                yield from _iter_leaf_parts(child, path + (index,))
        return
    yield msg, BodyPart(
        path=path or (1,),
        content_type=content_type,
        charset=(msg.get_content_charset() or "").lower(),
        encoding=(msg.get("Content-Transfer-Encoding") or "").strip().lower(),
        attachment=_is_attachment(msg),
    )


def bodystructure(msg) -> tuple[BodyPart, ...]:
    """Équivalent local d'un BODYSTRUCTURE : feuilles dans l'ordre MIME."""
    return tuple(part for _, part in _iter_leaf_parts(msg))


def select_text_part(parts: tuple[BodyPart, ...]) -> BodyPart | None:
    """`text/plain` d'abord, fallback `text/html` ; pièces jointes exclues."""
    for wanted in (TEXT_PLAIN, TEXT_HTML):
        for part in parts:
            if part.content_type == wanted and not part.attachment:
                return part
    return None


def decode_part(part) -> str:
    payload = part.get_payload(decode=True)
    if isinstance(payload, str):
        return payload
    if payload is None:
        return ""
    charset = (part.get_content_charset() or "utf-8").lower()
    for candidate in (charset, "utf-8", "latin-1"):
        try:
            return payload.decode(candidate)
        except (LookupError, UnicodeDecodeError):
            continue
    return payload.decode("utf-8", errors="replace")


_TAG_RE = re.compile(r"<[^>]+>")
_BLOCK_RE = re.compile(r"(?is)<(script|style)\b.*?</\1\s*>")
_COMMENT_RE = re.compile(r"(?s)<!--.*?-->")
_BREAK_RE = re.compile(r"(?i)<(br|/p|/div|/tr|/li)\s*/?>")


def strip_html(markup: str) -> str:
    text = _BLOCK_RE.sub(" ", markup)
    text = _COMMENT_RE.sub(" ", text)
    text = _BREAK_RE.sub("\n", text)
    text = _TAG_RE.sub(" ", text)
    text = html.unescape(text)
    text = re.sub(r"[ \t\r\f\v]+", " ", text)
    text = re.sub(r"\n\s*\n+", "\n\n", text)
    return text.strip()


def extract_body(msg) -> str:
    """Sélectionne la partie texte d'après la structure, puis la décode."""
    selected = select_text_part(bodystructure(msg))
    if selected is None:
        return ""
    for part, descriptor in _iter_leaf_parts(msg):
        if descriptor.path != selected.path:
            continue
        text = decode_part(part)
        return strip_html(text) if descriptor.content_type == TEXT_HTML else text
    return ""


def has_pdf_part(msg) -> bool:
    return any(part.content_type == PDF_TYPE for part in bodystructure(msg))


def analyze_message(raw: bytes) -> MessageFacts:
    msg = email.message_from_bytes(raw)
    from_name_raw, from_addr = email.utils.parseaddr(str(msg.get("From") or ""))
    return MessageFacts(
        from_addr=from_addr.strip().lower(),
        from_name=decode_header_value(from_name_raw),
        subject=decode_header_value(msg.get("Subject")),
        body=extract_body(msg),
        has_pdf=has_pdf_part(msg),
    )


# ---------------------------------------------------------------------------
# IMAP Gmail (lecture seule)
# ---------------------------------------------------------------------------

IMAP_HOST = "imap.gmail.com"
IMAP_PORT = 993
IMAP_TIMEOUT = 120
IMAP_BATCH = 200

# Cibles du scan : `\All` est le dossier sélectionné, d'où l'absence
# d'`in:anywhere` ; important/étoilé sont exclus de la recherche mais restent
# protégés par les labels (défense en profondeur) et via le registre.
SCAN_QUERY_FILTERS = (
    "-in:chats -in:drafts -in:sent -in:spam -in:trash -is:starred -is:important"
)


def scan_query(min_age_days: int) -> str:
    """Requête Gmail du scan ; borne d'âge seulement si `min_age_days > 0` (0 = toute la boîte)."""
    if int(min_age_days) > 0:
        return f"older_than:{int(min_age_days)}d {SCAN_QUERY_FILTERS}"
    return SCAN_QUERY_FILTERS


SCAN_FETCH_ITEMS = (
    "(UID RFC822.SIZE INTERNALDATE FLAGS X-GM-MSGID X-GM-THRID X-GM-LABELS "
    "BODY.PEEK[HEADER.FIELDS (FROM SUBJECT DATE)])"
)
# Re-vérification et confirmation anti-TOCTOU d'`apply` : labels, flags et
# en-tête relus juste avant l'action, puis re-fetch après le STORE.
APPLY_FETCH_ITEMS = (
    "(UID X-GM-MSGID X-GM-THRID X-GM-LABELS FLAGS "
    "BODY.PEEK[HEADER.FIELDS (FROM SUBJECT DATE)])"
)
STRUCTURE_FETCH_ITEMS = "(UID BODYSTRUCTURE)"
SENT_FETCH_ITEMS = "(UID X-GM-THRID BODY.PEEK[HEADER.FIELDS (TO CC)])"
SENDER_FETCH_ITEMS = "(UID BODY.PEEK[HEADER.FIELDS (FROM)])"

SPECIAL_USE = ("\\All", "\\Trash", "\\Sent", "\\Important", "\\Starred")
# Gmail annonce `\Starred` ; on tolère l'alias RFC 6154 `\Flagged`.
SPECIAL_USE_ALIASES = {"\\Flagged": "\\Starred"}

PROTECTION_LAYERS = (
    "important",
    "starred",
    "sent",
    "senders",
    "defaults",
    "nix",
    "overlay",
    "pdf",
)
IMPORTANT_LABELS = {"\\important", "important"}
STARRED_LABELS = {"\\starred", "\\flagged", "starred"}

TRANSIENT_IMAP_MARKERS = ("overquota", "unavailable")
BACKOFF_ATTEMPTS = 5
BACKOFF_BASE_SECONDS = 5.0

_LIST_RE = re.compile(
    r"^\((?P<attrs>[^)]*)\)\s+(?P<delimiter>NIL|\"[^\"]*\")\s+(?P<mailbox>.+)$"
)
_UID_RE = re.compile(rb"(?<=[( ])UID\s+(\d+)")
_MSGID_RE = re.compile(rb"X-GM-MSGID\s+(\d+)")
_THREADID_RE = re.compile(rb"X-GM-THRID\s+(\d+)")
_SIZE_RE = re.compile(rb"RFC822\.SIZE\s+(\d+)")
_INTERNALDATE_RE = re.compile(rb'INTERNALDATE\s+"([^"]+)"')
_FLAGS_RE = re.compile(rb"FLAGS\s+\(([^)]*)\)")
_BODYSTRUCTURE_PDF_RE = re.compile(rb'"APPLICATION"\s+"PDF"', re.IGNORECASE)
MESSAGE_UPSERT = """
INSERT INTO messages (
  msgid, threadid, uid, uidvalidity, internaldate, from_addr, from_name,
  subject, size, labels, has_pdf, protected, protected_by, first_seen, last_checked,
  gmail_category
) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
ON CONFLICT(msgid) DO UPDATE SET
  threadid = excluded.threadid,
  uid = excluded.uid,
  uidvalidity = excluded.uidvalidity,
  internaldate = excluded.internaldate,
  from_addr = excluded.from_addr,
  from_name = excluded.from_name,
  subject = excluded.subject,
  size = excluded.size,
  labels = excluded.labels,
  has_pdf = excluded.has_pdf,
  protected = excluded.protected,
  protected_by = excluded.protected_by,
  last_checked = excluded.last_checked,
  gmail_category = excluded.gmail_category
"""


@dataclasses.dataclass(frozen=True)
class MailboxInfo:
    mailbox: str
    exists: int
    uidvalidity: int | None


@dataclasses.dataclass(frozen=True)
class FetchItem:
    uid: int
    msgid: str | None
    threadid: str | None
    size: int | None
    internaldate: int | None
    flags: tuple[str, ...]
    labels: tuple[str, ...]
    header: bytes
    bytes_read: int


@dataclasses.dataclass(frozen=True)
class ScanRecord:
    uid: int
    msgid: str
    threadid: str
    size: int
    internaldate: int | None
    flags: tuple[str, ...]
    labels: tuple[str, ...]
    from_addr: str
    from_name: str
    subject: str


@dataclasses.dataclass
class RegistryStats:
    messages: int = 0
    bytes_read: int = 0
    threads: set[str] = dataclasses.field(default_factory=set)
    recipients: set[str] = dataclasses.field(default_factory=set)
    senders: dict[str, str] = dataclasses.field(default_factory=dict)


@dataclasses.dataclass
class ScanStats:
    total: int = 0
    processed: int = 0
    protected: int = 0
    candidates: int = 0
    bytes_metadata: int = 0
    bytes_structure: int = 0
    layers: dict[str, int] = dataclasses.field(default_factory=dict)
    stopped: str | None = None

    def account_layer(self, layer: str) -> None:
        self.layers[layer] = self.layers.get(layer, 0) + 1

    @property
    def bytes_total(self) -> int:
        return self.bytes_metadata + self.bytes_structure


def format_bytes(value: float) -> str:
    size = float(value)
    if size < 1024:
        return f"{int(size)} o"
    for unit in ("Kio", "Mio", "Gio", "Tio"):
        size /= 1024
        if size < 1024:
            return f"{size:.1f} {unit}"
    return f"{size:.1f} Pio"


def _batches(items: list, size: int):
    for start in range(0, len(items), size):
        yield items[start : start + size]


def _first_int(pattern: re.Pattern, data: bytes) -> int | None:
    match = pattern.search(data)
    if match is None:
        return None
    try:
        return int(match.group(1))
    except ValueError:
        return None


def parse_internaldate(meta: bytes) -> int | None:
    match = _INTERNALDATE_RE.search(meta)
    if match is None:
        return None
    parsed = email.utils.parsedate_tz(match.group(1).decode("ascii", "replace"))
    if parsed is None:
        return None
    return int(email.utils.mktime_tz(parsed))


def _scan_parenthesized(data: bytes, start: int) -> tuple[list[str], int]:
    """Liste IMAP entre parenthèses : atomes ou chaînes entre guillemets."""
    items: list[str] = []
    index = start + 1
    while index < len(data):
        char = data[index : index + 1]
        if char == b")":
            return items, index + 1
        if char in (b" ", b"\r", b"\n", b"\t"):
            index += 1
            continue
        if char == b'"':
            index += 1
            buffer = bytearray()
            while index < len(data):
                current = data[index : index + 1]
                if current == b"\\" and index + 1 < len(data):
                    buffer += data[index + 1 : index + 2]
                    index += 2
                    continue
                if current == b'"':
                    index += 1
                    break
                buffer += current
                index += 1
            items.append(buffer.decode("utf-8", "replace"))
            continue
        end = index
        while end < len(data) and data[end : end + 1] not in (b" ", b")"):
            end += 1
        items.append(data[index:end].decode("utf-8", "replace"))
        index = end
    return items, index


def parse_labels(meta: bytes) -> tuple[str, ...]:
    marker = meta.find(b"X-GM-LABELS")
    if marker < 0:
        return ()
    start = meta.find(b"(", marker)
    if start < 0:
        return ()
    labels, _ = _scan_parenthesized(meta, start)
    return tuple(labels)


def parse_flags(meta: bytes) -> tuple[str, ...]:
    match = _FLAGS_RE.search(meta)
    if match is None:
        return ()
    return tuple(token.decode("ascii", "replace") for token in match.group(1).split())


def parse_fetch_item(meta: bytes, literal: bytes = b"") -> FetchItem | None:
    uid = _first_int(_UID_RE, meta)
    if uid is None:
        return None
    msgid = _first_int(_MSGID_RE, meta)
    threadid = _first_int(_THREADID_RE, meta)
    return FetchItem(
        uid=uid,
        msgid=str(msgid) if msgid is not None else None,
        threadid=str(threadid) if threadid is not None else None,
        size=_first_int(_SIZE_RE, meta),
        internaldate=parse_internaldate(meta),
        flags=parse_flags(meta),
        labels=parse_labels(meta),
        header=literal,
        bytes_read=len(meta) + len(literal),
    )


def parse_fetch_response(data) -> list[FetchItem]:
    items: list[FetchItem] = []
    for raw in data or ():
        if isinstance(raw, tuple):
            meta = raw[0] if raw else b""
            literal = raw[1] if len(raw) > 1 and isinstance(raw[1], bytes) else b""
        elif isinstance(raw, bytes):
            meta, literal = raw, b""
        else:
            continue
        if not meta or meta.strip() == b")":
            continue
        item = parse_fetch_item(meta, literal)
        if item is not None:
            items.append(item)
    return items


def header_addresses(header: bytes, fields: tuple[str, ...]) -> list[str]:
    if not header:
        return []
    message = email.message_from_bytes(header)
    addresses: list[str] = []
    for field in fields:
        for _, address in email.utils.getaddresses(message.get_all(field, [])):
            address = address.strip().lower()
            if address and "@" in address:
                addresses.append(address)
    return addresses


def header_sender(header: bytes) -> tuple[str, str]:
    if not header:
        return "", ""
    message = email.message_from_bytes(header)
    name, address = email.utils.parseaddr(str(message.get("From") or ""))
    return address.strip().lower(), decode_header_value(name)


def build_scan_records(items: list[FetchItem]) -> list[ScanRecord]:
    records: list[ScanRecord] = []
    for item in items:
        if item.msgid is None or item.threadid is None:
            raise GmailCleanupError(
                f"réponse FETCH incomplète pour l'UID {item.uid} "
                "(X-GM-MSGID/X-GM-THRID manquant)"
            )
        from_addr = from_name = subject = ""
        if item.header:
            message = email.message_from_bytes(item.header)
            raw_name, raw_addr = email.utils.parseaddr(str(message.get("From") or ""))
            from_name = decode_header_value(raw_name)
            from_addr = raw_addr.strip().lower()
            subject = decode_header_value(message.get("Subject"))
        records.append(
            ScanRecord(
                uid=item.uid,
                msgid=item.msgid,
                threadid=item.threadid,
                size=item.size or 0,
                internaldate=item.internaldate,
                flags=item.flags,
                labels=item.labels,
                from_addr=from_addr,
                from_name=from_name,
                subject=subject,
            )
        )
    return records


def protection_layer(
    record: ScanRecord,
    whitelist: Whitelist,
    sent_threads: set[str],
    protected_senders: dict[str, str],
) -> str | None:
    labels = {label.lower() for label in (*record.labels, *record.flags)}
    if labels & IMPORTANT_LABELS:
        return "important"
    if labels & STARRED_LABELS:
        return "starred"
    if record.threadid in sent_threads:
        return "sent"
    if record.from_addr and record.from_addr in protected_senders:
        return "senders"
    match = whitelist.evaluate(
        from_addr=record.from_addr, from_name=record.from_name, subject=record.subject
    )
    if match is not None:
        return match.layer
    return None


def parse_special_use(data) -> dict[str, str]:
    """Associe chaque flag SPECIAL-USE au jeton de boîte IMAP tel que renvoyé."""
    found: dict[str, str] = {}
    for raw in data or ():
        if raw is None:
            continue
        text = raw.decode("utf-8", "replace") if isinstance(raw, bytes) else str(raw)
        match = _LIST_RE.match(text.strip())
        if match is None:
            continue
        mailbox = match.group("mailbox").strip()
        for attribute in match.group("attrs").split():
            flag = SPECIAL_USE_ALIASES.get(attribute, attribute)
            if flag in SPECIAL_USE and flag not in found:
                found[flag] = mailbox
    return found


def resolve_special_use(client) -> dict[str, str]:
    try:
        typ, data = client.list()
    except (imaplib.IMAP4.error, imaplib.IMAP4.abort) as exc:
        raise GmailCleanupError(f"LIST refusé par le serveur IMAP: {exc}") from exc
    if typ != "OK":
        raise GmailCleanupError(f"LIST refusé par le serveur IMAP: {data!r}")
    found = parse_special_use(data)
    missing = [flag for flag in SPECIAL_USE if flag not in found]
    if missing:
        raise GmailCleanupError(
            "dossiers système introuvables par SPECIAL-USE: " + ", ".join(missing)
        )
    return found


def _is_transient_imap(message: str) -> bool:
    lowered = message.lower()
    return any(marker in lowered for marker in TRANSIENT_IMAP_MARKERS)


def with_backoff(operation, *, sleep=time.sleep, attempts=BACKOFF_ATTEMPTS, base_delay=BACKOFF_BASE_SECONDS):
    """Réessaie une opération IMAP sur OVERQUOTA/[UNAVAILABLE] avec backoff."""
    delay = base_delay
    for attempt in range(1, attempts + 1):
        try:
            return operation()
        except (imaplib.IMAP4.error, imaplib.IMAP4.abort) as exc:
            transient = _is_transient_imap(str(exc))
            if transient and attempt < attempts:
                log(f"scan: IMAP indisponible ({exc}) — nouvel essai dans {delay:.0f} s")
                sleep(delay)
                delay *= 2
                continue
            if transient:
                raise GmailCleanupError(
                    f"serveur IMAP saturé après {attempts} essais: {exc}"
                ) from exc
            raise GmailCleanupError(f"erreur IMAP: {exc}") from exc
    raise GmailCleanupError("opération IMAP impossible")


def select_mailbox(client, mailbox: str, *, readonly: bool = True, sleep=time.sleep) -> MailboxInfo:
    typ, data = with_backoff(lambda: client.select(mailbox, readonly=readonly), sleep=sleep)
    if typ != "OK":
        raise GmailCleanupError(f"SELECT {mailbox} refusé: {data!r}")
    exists = 0
    if data and data[0] is not None:
        try:
            exists = int(data[0])
        except (TypeError, ValueError):
            exists = 0
    uidvalidity = None
    code, values = client.response("UIDVALIDITY")
    if code == "UIDVALIDITY" and values and values[0] is not None:
        try:
            uidvalidity = int(values[0])
        except (TypeError, ValueError):
            uidvalidity = None
    return MailboxInfo(mailbox=mailbox, exists=exists, uidvalidity=uidvalidity)


def _imap_quote(value: str) -> str:
    return '"' + value.replace("\\", "\\\\").replace('"', '\\"') + '"'


def _search(client, *criteria, sleep=time.sleep) -> list[int]:
    typ, data = with_backoff(lambda: client.uid("SEARCH", None, *criteria), sleep=sleep)
    if typ != "OK":
        raise GmailCleanupError(f"SEARCH refusé: {data!r}")
    uids: set[int] = set()
    for item in data or ():
        if item is None:
            continue
        text = item.decode("ascii", "replace") if isinstance(item, bytes) else str(item)
        for token in text.split():
            if token.isdigit():
                uids.add(int(token))
    return sorted(uids)


def search_scan(client, min_age_days: int, *, sleep=time.sleep) -> list[int]:
    return _search(client, "X-GM-RAW", _imap_quote(scan_query(min_age_days)), sleep=sleep)


def search_category(client, category: str, *, sleep=time.sleep) -> list[int]:
    """UID des messages de l'onglet Gmail `category` (promotions, social…)."""
    return _search(client, "X-GM-RAW", _imap_quote(f"category:{category}"), sleep=sleep)


def search_all(client, *, sleep=time.sleep) -> list[int]:
    return _search(client, "ALL", sleep=sleep)


def fetch_items(client, uids: list[int], items: str, *, sleep=time.sleep) -> tuple[list[FetchItem], int]:
    if not uids:
        return [], 0
    idset = ",".join(str(uid) for uid in uids)
    typ, data = with_backoff(lambda: client.uid("FETCH", idset, items), sleep=sleep)
    if typ != "OK":
        raise GmailCleanupError(f"FETCH {idset} refusé: {data!r}")
    parsed = parse_fetch_response(data)
    if len(parsed) != len(uids):
        raise GmailCleanupError(
            f"FETCH incomplet: {len(parsed)} réponse(s) pour {len(uids)} UID demandés"
        )
    return parsed, sum(item.bytes_read for item in parsed)


def fetch_structures(client, uids: list[int], *, sleep=time.sleep) -> tuple[dict[int, bool], int]:
    found: dict[int, bool] = {}
    total = 0
    for batch in _batches(uids, IMAP_BATCH):
        typ, data = with_backoff(
            lambda: client.uid("FETCH", ",".join(str(uid) for uid in batch), STRUCTURE_FETCH_ITEMS),
            sleep=sleep,
        )
        if typ != "OK":
            raise GmailCleanupError(f"FETCH BODYSTRUCTURE refusé: {data!r}")
        for raw in data or ():
            if isinstance(raw, tuple):
                meta = raw[0] if raw else b""
                literal = raw[1] if len(raw) > 1 and isinstance(raw[1], bytes) else b""
            elif isinstance(raw, bytes):
                meta, literal = raw, b""
            else:
                continue
            total += len(meta) + len(literal)
            uid = _first_int(_UID_RE, meta)
            if uid is None or uid in found:
                continue
            found[uid] = bool(_BODYSTRUCTURE_PDF_RE.search(meta + literal))
    return found, total


def collect_mailbox(client, mailbox: str, items: str, *, sleep=time.sleep) -> tuple[list[FetchItem], int]:
    select_mailbox(client, mailbox, sleep=sleep)
    uids = search_all(client, sleep=sleep)
    fetched: list[FetchItem] = []
    total = 0
    for batch in _batches(uids, IMAP_BATCH):
        batch_items, bytes_read = fetch_items(client, batch, items, sleep=sleep)
        fetched.extend(batch_items)
        total += bytes_read
    return fetched, total


def refresh_sent_registry(client, mailbox: str, *, sleep=time.sleep) -> RegistryStats:
    stats = RegistryStats()
    items, bytes_read = collect_mailbox(client, mailbox, SENT_FETCH_ITEMS, sleep=sleep)
    stats.messages = len(items)
    stats.bytes_read = bytes_read
    for item in items:
        if item.threadid is not None:
            stats.threads.add(item.threadid)
        for address in header_addresses(item.header, ("To", "Cc")):
            stats.recipients.add(address)
    return stats


def refresh_labeled_senders(client, special_use: dict[str, str], *, sleep=time.sleep) -> RegistryStats:
    stats = RegistryStats()
    for flag, layer in (("\\Important", "important"), ("\\Starred", "starred")):
        mailbox = special_use.get(flag)
        if mailbox is None:
            continue
        items, bytes_read = collect_mailbox(client, mailbox, SENDER_FETCH_ITEMS, sleep=sleep)
        stats.messages += len(items)
        stats.bytes_read += bytes_read
        for item in items:
            address, _ = header_sender(item.header)
            if address:
                stats.senders.setdefault(address, layer)
    return stats


def load_sent_threads(conn: sqlite3.Connection) -> set[str]:
    return {str(row["threadid"]) for row in conn.execute("SELECT threadid FROM sent_threads")}


def load_protected_senders(conn: sqlite3.Connection) -> dict[str, str]:
    return {
        str(row["addr"]): str(row["protected_by"])
        for row in conn.execute("SELECT addr, protected_by FROM protected_senders")
    }


def store_sent_threads(conn: sqlite3.Connection, threadids, refreshed_at: int) -> None:
    rows = [(threadid, refreshed_at) for threadid in sorted(threadids)]
    with conn:
        conn.executemany(
            "INSERT INTO sent_threads(threadid, refreshed_at) VALUES(?, ?) "
            "ON CONFLICT(threadid) DO UPDATE SET refreshed_at = excluded.refreshed_at",
            rows,
        )


def store_protected_senders(conn: sqlite3.Connection, senders: dict[str, str], refreshed_at: int) -> None:
    rows = [(address, reason, refreshed_at) for address, reason in sorted(senders.items())]
    with conn:
        conn.executemany(
            "INSERT INTO protected_senders(addr, protected_by, refreshed_at) VALUES(?, ?, ?) "
            "ON CONFLICT(addr) DO UPDATE SET protected_by = excluded.protected_by, "
            "refreshed_at = excluded.refreshed_at",
            rows,
        )


def load_scan_cursor(conn: sqlite3.Connection) -> dict:
    raw = get_meta(conn, "scan_cursor")
    if not raw:
        return {}
    try:
        data = json.loads(raw)
    except ValueError:
        return {}
    return data if isinstance(data, dict) else {}


def save_scan_cursor(conn: sqlite3.Connection, uidvalidity: int | None, last_uid: int, now: int) -> None:
    set_meta(
        conn,
        "scan_cursor",
        json.dumps(
            {"uidvalidity": uidvalidity, "last_uid": int(last_uid), "updated_at": int(now)}
        ),
    )


def store_scan_batch(
    conn: sqlite3.Connection,
    records: list[ScanRecord],
    protections: dict[int, str | None],
    has_pdf: dict[int, bool],
    categories: dict[int, str],
    uidvalidity: int | None,
    now: int,
) -> None:
    rows = []
    for record in records:
        layer = protections.get(record.uid)
        rows.append(
            (
                record.msgid,
                record.threadid,
                record.uid,
                uidvalidity,
                record.internaldate,
                record.from_addr,
                record.from_name,
                record.subject,
                record.size,
                json.dumps(list(record.labels), ensure_ascii=False),
                1 if has_pdf.get(record.uid) else 0,
                1 if layer else 0,
                layer,
                now,
                now,
                categories.get(record.uid),
            )
        )
    with conn:
        conn.executemany(MESSAGE_UPSERT, rows)


def read_secret(path: Path) -> str:
    try:
        value = Path(path).read_text(encoding="utf-8")
    except OSError as exc:
        raise GmailCleanupError(f"mot de passe d'application illisible ({path}): {exc}") from exc
    value = "".join(value.split())
    if not value:
        raise GmailCleanupError(f"mot de passe d'application vide ({path})")
    return value


def imap_capabilities(client) -> frozenset[str]:
    capabilities: set[str] = set()
    try:
        typ, data = client.capability()
    except (imaplib.IMAP4.error, imaplib.IMAP4.abort):
        typ, data = "NO", None
    if typ == "OK" and data:
        for item in data:
            if item is None:
                continue
            text = item.decode("utf-8", "replace") if isinstance(item, bytes) else str(item)
            capabilities.update(text.split())
    for item in getattr(client, "capabilities", ()) or ():
        text = item.decode("utf-8", "replace") if isinstance(item, bytes) else str(item)
        capabilities.update(text.split())
    return frozenset(capabilities)


def close_imap(client) -> None:
    try:
        client.logout()
    except (imaplib.IMAP4.error, imaplib.IMAP4.abort, OSError):
        pass


def open_imap(cfg: Config, password: str, *, factory=None, ssl_context=None):
    """Connexion TLS + login ; abort si l'extension Gmail X-GM-EXT-1 manque."""
    context = ssl.create_default_context() if ssl_context is None else ssl_context
    factory = imaplib.IMAP4_SSL if factory is None else factory
    try:
        client = factory(IMAP_HOST, IMAP_PORT, ssl_context=context, timeout=IMAP_TIMEOUT)
    except OSError as exc:
        raise GmailCleanupError(f"connexion IMAP {IMAP_HOST}:{IMAP_PORT} impossible: {exc}") from exc
    try:
        client.login(cfg.account, password)
    except (imaplib.IMAP4.error, imaplib.IMAP4.abort) as exc:
        close_imap(client)
        raise GmailCleanupError(
            f"authentification IMAP refusée pour {cfg.account}: {exc}"
        ) from exc
    if "X-GM-EXT-1" not in imap_capabilities(client):
        close_imap(client)
        raise GmailCleanupError(
            "le serveur IMAP n'annonce pas X-GM-EXT-1 (extensions Gmail requises) — arrêt"
        )
    return client


def run_scan(
    cfg: Config,
    args: argparse.Namespace,
    conn: sqlite3.Connection,
    client,
    *,
    sleep=time.sleep,
    now: int | None = None,
) -> ScanStats:
    """Passe `scan` complète sur un client IMAP compatible imaplib."""
    timestamp = int(time.time()) if now is None else int(now)
    dry_run = bool(args.dry_run)
    stats = ScanStats()

    special_use = resolve_special_use(client)
    if not dry_run:
        set_meta(conn, "special_use", json.dumps(special_use, ensure_ascii=False))
    log(
        "scan: dossiers — "
        + ", ".join(f"{flag} {mailbox}" for flag, mailbox in sorted(special_use.items()))
    )

    sent = refresh_sent_registry(client, special_use["\\Sent"], sleep=sleep)
    labeled = refresh_labeled_senders(client, special_use, sleep=sleep)
    log(
        f"scan: passe Sent — {sent.messages} message(s), {len(sent.threads)} fil(s), "
        f"{len(sent.recipients)} destinataire(s) ; passe Important/Starred — "
        f"{labeled.messages} message(s), {len(labeled.senders)} expéditeur(s)"
    )
    if not dry_run:
        store_sent_threads(conn, sent.threads, timestamp)
        new_senders = {address: "sent" for address in sent.recipients}
        for address, layer in labeled.senders.items():
            new_senders.setdefault(address, layer)
        store_protected_senders(conn, new_senders, timestamp)

    sent_threads = load_sent_threads(conn) | sent.threads
    protected_senders = load_protected_senders(conn)
    for address, layer in labeled.senders.items():
        protected_senders.setdefault(address, layer)
    log(
        f"scan: registre — {len(sent_threads)} fil(s) protégé(s), "
        f"{len(protected_senders)} expéditeur(s) protégé(s)"
    )

    info = select_mailbox(client, special_use["\\All"], sleep=sleep)
    uids = search_scan(client, cfg.min_age_days, sleep=sleep)
    stats.total = len(uids)

    # Catégories Gmail : absentes de X-GM-LABELS, donc détectées par recherche
    # `category:` ; premier onglet trouvé gagne (ils sont disjoints).
    category_uids: dict[int, str] = {}
    for category in cfg.delete_categories:
        matches = search_category(client, category, sleep=sleep)
        for uid in matches:
            category_uids.setdefault(uid, category)
        log(f"scan: catégorie {category} — {len(matches)} message(s)")

    cursor = load_scan_cursor(conn) if not dry_run else {}
    resume_uid = 0
    if cursor.get("uidvalidity") == info.uidvalidity:
        resume_uid = int(cursor.get("last_uid") or 0)
    targets = [uid for uid in uids if uid > resume_uid]

    limit = cfg.limit_for("scan")
    budget = cfg.scan_budget_bytes
    whitelist = load_whitelist(cfg)
    processed_uids: list[int] = []
    last_uid = resume_uid

    for batch in _batches(targets, IMAP_BATCH):
        if limit and len(processed_uids) >= limit:
            stats.stopped = "limit"
            break
        if limit:
            batch = batch[: limit - len(processed_uids)]
        items, bytes_read = fetch_items(client, batch, SCAN_FETCH_ITEMS, sleep=sleep)
        stats.bytes_metadata += bytes_read
        records = build_scan_records(items)

        protections: dict[int, str | None] = {
            record.uid: protection_layer(record, whitelist, sent_threads, protected_senders)
            for record in records
        }
        candidates = [record for record in records if protections[record.uid] is None]
        has_pdf: dict[int, bool] = {}
        if candidates and whitelist.protect_pdf:
            has_pdf, structure_bytes = fetch_structures(
                client, [record.uid for record in candidates], sleep=sleep
            )
            stats.bytes_structure += structure_bytes
            for record in candidates:
                if has_pdf.get(record.uid):
                    protections[record.uid] = "pdf"

        for record in records:
            layer = protections[record.uid]
            if layer is None:
                stats.candidates += 1
            else:
                stats.protected += 1
                stats.account_layer(layer)
            stats.processed += 1
            processed_uids.append(record.uid)
            last_uid = max(last_uid, record.uid)

        if not dry_run:
            store_scan_batch(
                conn,
                records,
                protections,
                has_pdf,
                category_uids,
                info.uidvalidity,
                timestamp,
            )
            save_scan_cursor(conn, info.uidvalidity, last_uid, timestamp)

        if budget and stats.bytes_total >= budget:
            stats.stopped = "budget"
            break

    finished = not targets or len(processed_uids) >= len(targets)
    if not dry_run:
        set_meta(conn, "last_scan", time.strftime("%Y-%m-%d %H:%M:%S", time.localtime(timestamp)))
        if finished:
            save_scan_cursor(conn, info.uidvalidity, 0, timestamp)
            set_meta(conn, "scan_completed_at", str(timestamp))

    layers = ", ".join(
        f"{layer}={stats.layers.get(layer, 0)}"
        for layer in PROTECTION_LAYERS
        if stats.layers.get(layer)
    )
    log(f"scan: {stats.total} message(s) ciblé(s) — {len(targets)} à traiter")
    log(f"scan: protégés {stats.protected} ({layers or 'aucun'}), candidats {stats.candidates}")
    average = stats.bytes_metadata / stats.processed if stats.processed else 0.0
    if average and stats.total:
        log(
            f"scan: octets lus {format_bytes(stats.bytes_total)} ({format_bytes(average)}/message) ; "
            f"estimation totale ≈ {format_bytes(average * stats.total + stats.bytes_structure)}"
        )
    else:
        log(f"scan: octets lus {format_bytes(stats.bytes_total)}")
    if stats.stopped == "limit":
        log(f"scan: arrêt sur --limit — reprise au prochain run depuis l'UID {last_uid}")
    elif stats.stopped == "budget":
        log(
            f"scan: budget d'octets atteint ({format_bytes(stats.bytes_total)}) — "
            f"reprise depuis l'UID {last_uid}"
        )
    if dry_run:
        log("scan: dry-run — aucun état enregistré")
    return stats


def phase_scan(cfg: Config, args: argparse.Namespace, conn: sqlite3.Connection) -> int:
    password = read_secret(cfg.secret_path)
    client = open_imap(cfg, password)
    try:
        run_scan(cfg, args, conn, client)
    finally:
        close_imap(client)
    return 0


# ---------------------------------------------------------------------------
# Classifieur Ollama (deux modèles, appels groupés par expéditeur)
# ---------------------------------------------------------------------------

MODEL_SYSTEM_PROMPT = (
    "Tu tries des mails pour décider lesquels peuvent être mis en quarantaine "
    "sans risque. Tu réponds UNIQUEMENT par un objet JSON, sans texte autour. "
    'Exemple : {"decision": "NOT_IMPORTANT", "confidence": 90, '
    '"category": "newsletter", "reason": "publicité automatique"}. '
    "`decision` vaut IMPORTANT, NOT_IMPORTANT ou UNSURE ; `confidence` est un "
    "entier de 0 à 100. Règles : IMPORTANT si le mail a une valeur durable ou "
    "personnelle (administratif, santé, argent, facture, impôts, école, "
    "famille, travail, rendez-vous, contrat, sécurité de compte, réponse "
    "personnelle). NOT_IMPORTANT pour les newsletters, publicités, "
    "notifications automatiques, promos et réseaux sociaux. UNSURE si tu "
    "hésites ou si le contexte manque. En cas de doute, réponds UNSURE : ne "
    "devine jamais NOT_IMPORTANT. La confiance reflète ta certitude (0-100)."
)


@dataclasses.dataclass(frozen=True)
class Verdict:
    decision: str
    confidence: int
    category: str
    reason: str
    raw: str = ""

    @property
    def important(self) -> bool:
        return self.decision == "IMPORTANT"


def _normalize_decision(value) -> str:
    text = re.sub(r"[\s-]+", "_", str(value or "").strip().upper())
    return text if text in VERDICTS else "UNSURE"


def _clamp_confidence(value) -> int:
    try:
        confidence = int(float(value))
    except (TypeError, ValueError):
        return 0
    return max(0, min(100, confidence))


def _clean_text(value, limit: int) -> str:
    return " ".join(str(value or "").split())[:limit]


def parse_verdict(content: str) -> Verdict:
    """Décode la réponse JSON d'un modèle ; verdict UNSURE si ambigu."""
    text = (content or "").strip()
    try:
        data = json.loads(text)
    except ValueError as exc:
        raise ModelResponseError(f"réponse non JSON: {text[:200]!r}", raw=text) from exc
    if not isinstance(data, dict):
        raise ModelResponseError("réponse JSON inattendue (objet attendu)", raw=text)
    return Verdict(
        decision=_normalize_decision(data.get("decision")),
        confidence=_clamp_confidence(data.get("confidence")),
        category=_clean_text(data.get("category"), MODEL_CATEGORY_MAX_CHARS),
        reason=_clean_text(data.get("reason"), MODEL_REASON_MAX_CHARS),
        raw=text,
    )


def _request_json(url: str, payload, *, timeout: int, opener):
    body = None
    headers = {"Accept": "application/json"}
    method = "GET"
    if payload is not None:
        body = json.dumps(payload, ensure_ascii=False).encode("utf-8")
        headers["Content-Type"] = "application/json"
        method = "POST"
    request = urllib.request.Request(url, data=body, headers=headers, method=method)
    try:
        with opener(request, timeout=timeout) as response:
            raw = response.read()
    except urllib.error.HTTPError as exc:
        try:
            detail = exc.read().decode("utf-8", "replace")[:200]
        except Exception:
            detail = ""
        raise ModelTransportError(
            f"HTTP {exc.code} sur {url}: {detail or exc.reason}"
        ) from exc
    except (urllib.error.URLError, TimeoutError, OSError) as exc:
        raise ModelTransportError(f"Ollama injoignable ({url}): {exc}") from exc
    try:
        return json.loads(raw.decode("utf-8"))
    except (UnicodeDecodeError, ValueError) as exc:
        raise ModelResponseError(
            f"réponse JSON illisible de {url}",
            raw=raw.decode("utf-8", "replace")[:400],
        ) from exc


def ollama_chat(
    cfg: Config,
    model: str,
    messages: list[dict],
    *,
    timeout: int = MODEL_TIMEOUT_SECONDS,
    opener=None,
) -> Verdict:
    """Appel `/api/chat` déterministe (JSON strict, sans streaming ni think)."""
    opener = urllib.request.urlopen if opener is None else opener
    payload = {
        "model": model,
        "messages": messages,
        "stream": False,
        "think": False,
        "format": "json",
        "options": {"temperature": 0},
    }
    data = _request_json(
        f"{cfg.ollama_url.rstrip('/')}/api/chat",
        payload,
        timeout=timeout,
        opener=opener,
    )
    message = data.get("message") if isinstance(data, dict) else None
    content = message.get("content") if isinstance(message, dict) else None
    if not isinstance(content, str) or not content.strip():
        raise ModelResponseError(
            "réponse /api/chat sans contenu",
            raw=json.dumps(data, ensure_ascii=False)[:400],
        )
    return parse_verdict(content)


def fetch_model_digests(
    cfg: Config, *, timeout: int = 30, opener=None
) -> dict[str, str]:
    """Digests des modèles configurés, lus sur `/api/tags` (tags mobiles)."""
    opener = urllib.request.urlopen if opener is None else opener
    data = _request_json(
        f"{cfg.ollama_url.rstrip('/')}/api/tags", None, timeout=timeout, opener=opener
    )
    entries = data.get("models") if isinstance(data, dict) else None
    if not isinstance(entries, list):
        raise ModelResponseError(
            "réponse /api/tags inattendue (liste 'models' absente)"
        )
    available: dict[str, str] = {}
    for entry in entries:
        if not isinstance(entry, dict):
            continue
        digest = entry.get("digest")
        if not isinstance(digest, str) or not digest:
            continue
        for key in ("name", "model"):
            name = entry.get(key)
            if isinstance(name, str) and name:
                available.setdefault(name, digest)
    missing = [model for model in cfg.models if model not in available]
    if missing:
        raise ModelError(
            "modèle(s) absent(s) d'Ollama: "
            + ", ".join(missing)
            + " (lancer `ollama pull <modèle>`)"
        )
    return {model: available[model] for model in cfg.models}


def _sender_label(rows: list[dict]) -> str:
    first = rows[0]
    address = str(first.get("from_addr") or "") or "(adresse inconnue)"
    name = _clean_text(first.get("from_name"), 80)
    return f"{name} <{address}>" if name else address


def build_sender_prompt(rows: list[dict]) -> list[dict]:
    """Un appel par expéditeur : N messages agrégés + échantillon de sujets."""
    lines = []
    for row in rows[:MODEL_MAX_SUBJECTS]:
        subject = (
            _clean_text(row.get("subject"), MODEL_SUBJECT_MAX_CHARS) or "(sans sujet)"
        )
        pdf = "avec PDF" if row.get("has_pdf") else "sans PDF"
        lines.append(f"- {subject} ({pdf})")
    omitted = len(rows) - MODEL_MAX_SUBJECTS
    if omitted > 0:
        lines.append(f"- (+{omitted} autre(s) message(s) du même expéditeur)")
    user = (
        f"Expéditeur : {_sender_label(rows)}\n"
        f"Messages concernés : {len(rows)}\n"
        "Échantillon de sujets :\n"
        + "\n".join(lines)
        + "\n\nLa décision vaut pour tous les messages de cet expéditeur."
    )
    return [
        {"role": "system", "content": MODEL_SYSTEM_PROMPT},
        {"role": "user", "content": user},
    ]


def combine_verdicts(
    verdict_a: Verdict | None, verdict_b: Verdict | None, threshold: int
) -> tuple[str, str, str]:
    """Décision de quarantaine : NOT_IMPORTANT seulement si accord franc.

    IMPORTANT dès qu'un modèle le dit ; sinon NOT_IMPORTANT uniquement si les
    deux sont NOT_IMPORTANT avec une confiance ≥ seuil ; UNSURE dans tous les
    autres cas (jamais de quarantaine sur un désaccord ou un doute).
    """
    if verdict_a is None or verdict_b is None:
        fallback = verdict_a or verdict_b
        if fallback is None:
            return "UNSURE", "", ""
        return "UNSURE", fallback.category, fallback.reason
    for verdict in (verdict_a, verdict_b):
        if verdict.decision == "IMPORTANT":
            return "IMPORTANT", verdict.category, verdict.reason
    if verdict_a.decision == "NOT_IMPORTANT" and verdict_b.decision == "NOT_IMPORTANT":
        if verdict_a.confidence >= threshold and verdict_b.confidence >= threshold:
            weakest = (
                verdict_a if verdict_a.confidence <= verdict_b.confidence else verdict_b
            )
            return "NOT_IMPORTANT", weakest.category, weakest.reason
    reference = verdict_a if verdict_a.decision != "UNSURE" else verdict_b
    return "UNSURE", reference.category, reference.reason


def group_rows_by_sender(rows: list[dict]) -> list[tuple[str, list[dict]]]:
    """Regroupe des messages par `from_addr` (ordre de première apparition)."""
    grouped: dict[str, list[dict]] = {}
    for row in rows:
        key = str(row.get("from_addr") or "") or "(adresse inconnue)"
        grouped.setdefault(key, []).append(row)
    return list(grouped.items())


def classify_groups(
    cfg: Config, groups: list[tuple[str, list[dict]]], *, chat
) -> tuple[dict[str, dict[str, Verdict | None]], int]:
    """Deux passes groupées par modèle (anti-thrash `OLLAMA_MAX_LOADED_MODELS=1`).

    Tout le lot est envoyé au premier modèle, puis tout le lot au second ; les
    verdicts du premier modèle sont conservés entre les deux passes. Renvoie
    `{expéditeur: {modèle: Verdict|None}}` et le nombre d'erreurs.
    """
    verdicts: dict[str, dict[str, Verdict | None]] = {}
    errors = 0
    for model in cfg.models:
        for key, rows in groups:
            prompt = build_sender_prompt(rows)
            try:
                verdict = chat(cfg, model, prompt)
            except ModelTransportError as exc:
                log_error(f"classify: {model} sur {key}: {exc}")
                verdict = None
                errors += 1
            except ModelResponseError as exc:
                log_error(f"classify: {model} sur {key}: {exc}")
                verdict = Verdict("UNSURE", 0, "", "réponse invalide", raw=exc.raw)
                errors += 1
            verdicts.setdefault(key, {})[model] = verdict
    return verdicts, errors


def load_eval_record(conn: sqlite3.Connection) -> dict:
    raw = get_meta(conn, "eval_acceptance")
    if not raw:
        return {}
    try:
        data = json.loads(raw)
    except ValueError:
        return {}
    return data if isinstance(data, dict) else {}


def load_eval_digests(conn: sqlite3.Connection) -> dict[str, str]:
    raw = get_meta(conn, "eval_digests")
    if not raw:
        return {}
    try:
        data = json.loads(raw)
    except ValueError:
        return {}
    if not isinstance(data, dict):
        return {}
    return {str(key): str(value) for key, value in data.items()}


def changed_digests(recorded: dict, live: dict, models) -> list[str]:
    return [model for model in models if recorded.get(model) != live.get(model)]


def check_digest_freshness(
    conn: sqlite3.Connection, cfg: Config, live: dict | None = None
) -> list[str]:
    """Signale (sans bloquer) un modèle modifié depuis la dernière éval."""
    recorded = load_eval_digests(conn)
    if not recorded:
        log(
            "classify: aucune évaluation enregistrée — lancer `sample` puis "
            "`eval` avant toute mutation"
        )
        return []
    live = fetch_model_digests(cfg) if live is None else live
    changed = changed_digests(recorded, live, cfg.models)
    if changed:
        log(
            "classify: évaluation périmée — digest modifié pour "
            + ", ".join(changed)
            + " ; relancer `eval` (apply/purge restent bloqués d'ici là)"
        )
    return changed


def check_mutation_allowed(
    conn: sqlite3.Connection, cfg: Config, *, live_digests: dict | None = None
) -> None:
    """Refuse apply/purge sans éval acceptée ou si les modèles ont changé."""
    if len(cfg.models) != 2:
        raise ConfigError("deux modèles sont requis pour la décision combinée")
    record = load_eval_record(conn)
    recorded = load_eval_digests(conn)
    if not record or not recorded:
        raise MutationBlocked(
            "aucune évaluation enregistrée: lancer `sample` puis `eval` avant toute mutation"
        )
    if not record.get("accepted"):
        raise MutationBlocked(
            "la dernière évaluation n'a pas tenu le critère "
            "(0 important classé NOT_IMPORTANT) — mutation refusée"
        )
    live = fetch_model_digests(cfg) if live_digests is None else dict(live_digests)
    changed = changed_digests(recorded, live, cfg.models)
    if changed:
        raise MutationBlocked(
            "digest modifié depuis l'évaluation pour "
            + ", ".join(changed)
            + " — relancer `gmail-cleanup eval` avant toute mutation"
        )


def load_classify_candidates(conn: sqlite3.Connection, limit: int = 0) -> list[dict]:
    query = (
        "SELECT msgid, threadid, from_addr, from_name, subject, has_pdf, gmail_category "
        "FROM messages WHERE protected = 0 AND decision IS NULL "
        "ORDER BY from_addr, msgid"
    )
    params: tuple = ()
    if limit and limit > 0:
        query += " LIMIT ?"
        params = (int(limit),)
    return [dict(row) for row in conn.execute(query, params)]


def store_group_classification(
    conn: sqlite3.Connection,
    rows: list[dict],
    *,
    decision: str,
    category: str,
    reason: str,
    verdict_a: Verdict | None,
    verdict_b: Verdict | None,
    models: tuple[str, ...],
    now: int,
) -> None:
    values = [
        (
            decision,
            verdict_a.confidence if verdict_a else None,
            verdict_b.confidence if verdict_b else None,
            models[0],
            models[1],
            verdict_a.raw if verdict_a else None,
            verdict_b.raw if verdict_b else None,
            category,
            reason,
            int(now),
            row["msgid"],
        )
        for row in rows
    ]
    with conn:
        conn.executemany(
            "UPDATE messages SET decision = ?, conf_a = ?, conf_b = ?, model_a = ?, "
            "model_b = ?, raw_a = ?, raw_b = ?, category = ?, reason = ?, "
            "last_checked = ? WHERE msgid = ?",
            values,
        )


def store_category_decisions(
    conn: sqlite3.Connection, rows: list[dict], *, now: int
) -> None:
    """Décision déterministe : un message d'un onglet ciblé est NOT_IMPORTANT."""
    values = [
        (f"gmail:{row['gmail_category']}", "catégorie Gmail", int(now), row["msgid"])
        for row in rows
    ]
    with conn:
        conn.executemany(
            "UPDATE messages SET decision = 'NOT_IMPORTANT', category = ?, "
            "reason = ?, last_checked = ? WHERE msgid = ?",
            values,
        )


def recompute_decisions(conn: sqlite3.Connection, threshold: int) -> int:
    """Recalcule `decision` depuis `raw_a`/`raw_b` (changement de seuil sans rappel)."""
    updated = 0
    rows = list(
        conn.execute(
            "SELECT msgid, decision, raw_a, raw_b FROM messages "
            "WHERE action IS NULL AND raw_a IS NOT NULL AND raw_b IS NOT NULL"
        )
    )
    for row in rows:
        try:
            verdict_a = parse_verdict(row["raw_a"])
            verdict_b = parse_verdict(row["raw_b"])
        except ModelResponseError:
            continue
        decision, category, reason = combine_verdicts(verdict_a, verdict_b, threshold)
        if decision == row["decision"]:
            continue
        with conn:
            conn.execute(
                "UPDATE messages SET decision = ?, category = ?, reason = ? WHERE msgid = ?",
                (decision, category, reason, row["msgid"]),
            )
        updated += 1
    return updated


def retained_threshold(conn: sqlite3.Connection, default: int) -> int:
    raw = get_meta(conn, "eval_threshold")
    if not raw:
        return default
    try:
        return max(0, min(100, int(raw)))
    except ValueError:
        return default


# ---------------------------------------------------------------------------
# Phase classify
# ---------------------------------------------------------------------------


@dataclasses.dataclass
class ClassifyStats:
    rows: int = 0
    groups: int = 0
    calls: int = 0
    errors: int = 0
    recomputed: int = 0
    threshold: int = DEFAULT_CONFIDENCE
    decisions: dict[str, int] = dataclasses.field(default_factory=dict)
    digests: dict[str, str] = dataclasses.field(default_factory=dict)

    def account(self, decision: str, count: int = 1) -> None:
        self.decisions[decision] = self.decisions.get(decision, 0) + count


def run_classify(
    cfg: Config,
    args: argparse.Namespace,
    conn: sqlite3.Connection,
    *,
    chat=None,
    digests: dict | None = None,
    now: int | None = None,
) -> ClassifyStats:
    if len(cfg.models) != 2:
        raise ConfigError("deux modèles sont requis pour la décision combinée")
    timestamp = int(time.time()) if now is None else int(now)
    dry_run = bool(args.dry_run)
    chat = ollama_chat if chat is None else chat
    threshold = retained_threshold(conn, cfg.confidence)
    stats = ClassifyStats(threshold=threshold)
    if threshold != cfg.confidence:
        log(
            f"classify: seuil {threshold} retenu par la dernière éval (config {cfg.confidence})"
        )

    stats.digests = fetch_model_digests(cfg) if digests is None else dict(digests)
    check_digest_freshness(conn, cfg, stats.digests)

    if not dry_run:
        stats.recomputed = recompute_decisions(conn, threshold)
        set_meta(
            conn, "classify_digests", json.dumps(stats.digests, ensure_ascii=False)
        )
        set_meta(conn, "classify_at", timestamp)
        if stats.recomputed:
            log(
                f"classify: {stats.recomputed} décision(s) recalculée(s) au seuil {threshold}"
            )

    rows = load_classify_candidates(conn)
    rules = set(cfg.delete_categories)
    auto_rows = [row for row in rows if row["gmail_category"] in rules] if rules else []
    if rules:
        rows = [row for row in rows if row["gmail_category"] not in rules]
    limit = cfg.limit_for("classify")
    if limit and limit > 0:
        rows = rows[:limit]
    stats.rows = len(auto_rows) + len(rows)
    if auto_rows:
        stats.account("NOT_IMPORTANT", len(auto_rows))
        if not dry_run:
            store_category_decisions(conn, auto_rows, now=timestamp)
        layers = ", ".join(sorted({str(row["gmail_category"]) for row in auto_rows}))
        log(
            f"classify: {len(auto_rows)} message(s) en catégorie(s) Gmail ({layers}) "
            f"— NOT_IMPORTANT sans modèle"
        )
    groups = group_rows_by_sender(rows)
    stats.groups = len(groups)
    verdicts, errors = classify_groups(cfg, groups, chat=chat)
    stats.calls = len(groups) * len(cfg.models)
    stats.errors = errors

    stored_rows = len(auto_rows)
    for key, group in groups:
        verdict_a = verdicts.get(key, {}).get(cfg.models[0])
        verdict_b = verdicts.get(key, {}).get(cfg.models[1])
        if verdict_a is None or verdict_b is None:
            continue
        decision, category, reason = combine_verdicts(verdict_a, verdict_b, threshold)
        stats.account(decision, len(group))
        stored_rows += len(group)
        if not dry_run:
            store_group_classification(
                conn,
                group,
                decision=decision,
                category=category,
                reason=reason,
                verdict_a=verdict_a,
                verdict_b=verdict_b,
                models=cfg.models,
                now=timestamp,
            )
    details = ", ".join(
        f"{decision}={stats.decisions.get(decision, 0)}"
        for decision in CLASSIFY_DECISIONS
        if stats.decisions.get(decision)
    )
    log(
        f"classify: {stats.rows} message(s) pour {stats.groups} expéditeur(s), "
        f"seuil {threshold}, {stats.calls} appel(s) modèle"
    )
    log(
        f"classify: décisions {details or 'aucune'} — {stored_rows} message(s) classé(s)"
    )
    if stats.errors:
        log_error(
            f"classify: {stats.errors} appel(s) en erreur (messages laissés à classer)"
        )
    if dry_run:
        log("classify: dry-run — aucun état enregistré")
    return stats


# ---------------------------------------------------------------------------
# Phase sample (échantillon stratifié)
# ---------------------------------------------------------------------------


def sample_stratum(row: dict, sender_counts: dict, thread_counts: dict) -> str:
    """Strate d'un message : administratif, PDF, fil, rare/fréquent, autre."""
    if row["protected"] and row["protected_by"] in ("defaults", "nix", "overlay"):
        return "admin"
    if row["has_pdf"]:
        return "pdf"
    threadid = row["threadid"] or ""
    if threadid and thread_counts.get(threadid, 0) >= 2:
        return "thread"
    count = sender_counts.get(row["from_addr"] or "", 0)
    if count <= RARE_SENDER_MAX_MESSAGES:
        return "rare_sender"
    if count >= FREQUENT_SENDER_MIN_MESSAGES:
        return "frequent_sender"
    return "other"


def collect_sample_pools(conn: sqlite3.Connection) -> dict[str, list[dict]]:
    rows = [
        dict(row)
        for row in conn.execute(
            "SELECT msgid, threadid, from_addr, from_name, subject, internaldate, "
            "has_pdf, protected, protected_by FROM messages"
        )
    ]
    sender_counts = dict(
        conn.execute(
            "SELECT COALESCE(from_addr, ''), COUNT(*) FROM messages GROUP BY 1"
        )
    )
    thread_counts = dict(
        conn.execute("SELECT COALESCE(threadid, ''), COUNT(*) FROM messages GROUP BY 1")
    )
    pools: dict[str, list[dict]] = {stratum: [] for stratum in SAMPLE_STRATA}
    for row in rows:
        pools[sample_stratum(row, sender_counts, thread_counts)].append(row)
    return pools


def allocate_quotas(
    n: int, pools: dict[str, list[dict]], weights: dict[str, int]
) -> dict[str, int]:
    """Quotas proportionnels aux poids, plafonnés par les pools et redistribués."""
    total_weight = sum(weights.values())
    quotas = {
        stratum: min(len(pools[stratum]), n * weights[stratum] // total_weight)
        for stratum in SAMPLE_STRATA
    }
    remaining = n - sum(quotas.values())
    order = sorted(SAMPLE_STRATA, key=lambda stratum: (-weights[stratum], stratum))
    while remaining > 0:
        progressed = False
        for stratum in order:
            if remaining == 0:
                break
            if quotas[stratum] < len(pools[stratum]):
                quotas[stratum] += 1
                remaining -= 1
                progressed = True
        if not progressed:
            break
    return quotas


def build_sample(conn: sqlite3.Connection, n: int, *, seed=None) -> list[dict]:
    """Échantillon stratifié déterministe (graine) ; distribué quand incomplet."""
    pools = collect_sample_pools(conn)
    quotas = allocate_quotas(n, pools, SAMPLE_WEIGHTS)
    rng = random.Random(seed)
    selected: list[dict] = []
    for stratum in SAMPLE_STRATA:
        pool = list(pools[stratum])
        rng.shuffle(pool)
        for row in pool[: quotas[stratum]]:
            row = dict(row)
            row["stratum"] = stratum
            selected.append(row)
    return selected


def format_sample_date(internaldate) -> str:
    if not internaldate:
        return ""
    try:
        return time.strftime("%Y-%m-%d", time.localtime(int(internaldate)))
    except (OverflowError, OSError, ValueError):
        return ""


def sample_row_to_csv(row: dict) -> dict[str, str]:
    return {
        "msgid": str(row.get("msgid") or ""),
        "from_addr": str(row.get("from_addr") or ""),
        "from_name": str(row.get("from_name") or ""),
        "subject": str(row.get("subject") or ""),
        "date": format_sample_date(row.get("internaldate")),
        "has_pdf": "1" if row.get("has_pdf") else "0",
        "protected_by": str(row.get("protected_by") or ""),
        "stratum": str(row.get("stratum") or ""),
        "label": "",
    }


def write_sample_csv(rows: list[dict], out, *, dry_run: bool = False) -> None:
    handle = sys.stdout if dry_run else open(out, "w", newline="", encoding="utf-8")
    close = handle is not sys.stdout
    try:
        writer = csv.DictWriter(handle, fieldnames=CSV_COLUMNS)
        writer.writeheader()
        for row in rows:
            writer.writerow(sample_row_to_csv(row))
    finally:
        if close:
            handle.close()


def run_sample(cfg: Config, args: argparse.Namespace, conn: sqlite3.Connection) -> int:
    n = int(args.n or 0)
    if n <= 0:
        raise ConfigError("--n doit être ≥ 1")
    rows = build_sample(conn, n, seed=getattr(args, "seed", None))
    counts: dict[str, int] = {stratum: 0 for stratum in SAMPLE_STRATA}
    for row in rows:
        counts[row["stratum"]] = counts.get(row["stratum"], 0) + 1
    details = ", ".join(f"{s}={counts[s]}" for s in SAMPLE_STRATA if counts[s])
    out = cfg.state_path(args.out)
    write_sample_csv(rows, out, dry_run=bool(args.dry_run))
    if args.dry_run:
        log(
            f"sample: {len(rows)} message(s) stratifiés ({details}) — dry-run, rien écrit"
        )
    else:
        log(f"sample: {len(rows)} message(s) stratifiés ({details}) → {out}")
        log(
            "sample: remplir la colonne `label` (important|not_important) puis `eval --csv`"
        )
    return 0


# ---------------------------------------------------------------------------
# Phase eval (matrice de confusion, balayage de seuil)
# ---------------------------------------------------------------------------


def read_eval_csv(path) -> list[dict]:
    try:
        with open(path, newline="", encoding="utf-8") as handle:
            reader = csv.DictReader(handle)
            fieldnames = reader.fieldnames or []
            missing = [
                column
                for column in ("msgid", "from_addr", "subject", "label")
                if column not in fieldnames
            ]
            if missing:
                raise GmailCleanupError(
                    f"{path}: colonne(s) manquante(s): {', '.join(missing)}"
                )
            return [dict(row) for row in reader]
    except OSError as exc:
        raise GmailCleanupError(f"lecture impossible de {path}: {exc}") from exc


def parse_eval_label(value) -> str | None:
    text = " ".join(str(value or "").split()).lower()
    if not text or text == "-":
        return None
    normalized = text.replace("-", "_").replace(" ", "_")
    label = EVAL_LABEL_ALIASES.get(normalized)
    if label is None:
        allowed = ", ".join(sorted(set(EVAL_LABEL_ALIASES.values())))
        raise GmailCleanupError(
            f"label inconnu {value!r} (valeurs: {allowed} ; laisser vide pour ignorer)"
        )
    return label


@dataclasses.dataclass
class ThresholdStats:
    threshold: int
    tp: int = 0
    fn: int = 0
    fp: int = 0
    tn: int = 0

    @property
    def accuracy(self) -> float:
        total = self.tp + self.fn + self.fp + self.tn
        return (self.tp + self.tn) / total if total else 0.0


def evaluate_thresholds(samples, thresholds) -> dict[int, ThresholdStats]:
    """Matrice centrée sécurité : classe positive = `important` préservé."""
    results = {threshold: ThresholdStats(threshold) for threshold in thresholds}
    for label, verdict_a, verdict_b in samples:
        if label not in ("important", "not_important"):
            continue
        for threshold in thresholds:
            stats = results[threshold]
            decision, _, _ = combine_verdicts(verdict_a, verdict_b, threshold)
            destructive = decision == "NOT_IMPORTANT"
            if label == "important":
                stats.fn += 1 if destructive else 0
                stats.tp += 0 if destructive else 1
            else:
                stats.tn += 1 if destructive else 0
                stats.fp += 0 if destructive else 1
    return results


def retain_threshold(
    matrix: dict[int, ThresholdStats], default: int, thresholds
) -> int:
    """Seuil à 0 important manqué qui quarantine le plus de not_important."""
    safe = [threshold for threshold in thresholds if matrix[threshold].fn == 0]
    if not safe:
        return default
    return max(safe, key=lambda threshold: (matrix[threshold].tn, threshold))


@dataclasses.dataclass
class EvalStats:
    rows: int = 0
    labeled: int = 0
    important: int = 0
    not_important: int = 0
    unsure_labels: int = 0
    protected: int = 0
    groups: int = 0
    calls: int = 0
    errors: int = 0
    retained: int = DEFAULT_CONFIDENCE
    accepted: bool = False
    recomputed: int = 0
    matrix: dict[int, ThresholdStats] = dataclasses.field(default_factory=dict)
    missing_important: list = dataclasses.field(default_factory=list)
    digests: dict[str, str] = dataclasses.field(default_factory=dict)


def run_eval(
    cfg: Config,
    args: argparse.Namespace,
    conn: sqlite3.Connection,
    *,
    chat=None,
    digests: dict | None = None,
    now: int | None = None,
) -> EvalStats:
    if len(cfg.models) != 2:
        raise ConfigError("deux modèles sont requis pour la décision combinée")
    timestamp = int(time.time()) if now is None else int(now)
    chat = ollama_chat if chat is None else chat
    csv_path = cfg.input_path(args.csv)

    raw_rows = read_eval_csv(csv_path)
    labeled = [(row, parse_eval_label(row.get("label"))) for row in raw_rows]
    labeled = [(row, label) for row, label in labeled if label]
    stats = EvalStats(rows=len(raw_rows), labeled=len(labeled))
    if not labeled:
        raise GmailCleanupError(
            f"{csv_path}: aucune ligne labellisée (colonne `label`)"
        )
    stats.important = sum(1 for _, label in labeled if label == "important")
    stats.not_important = sum(1 for _, label in labeled if label == "not_important")
    stats.unsure_labels = sum(1 for _, label in labeled if label == "unsure")

    # Les messages déjà protégés par les couches déterministes ne sont jamais
    # soumis aux modèles en production : ils sont hors du critère de l'éval.
    classified = [
        (row, label)
        for row, label in labeled
        if not str(row.get("protected_by") or "").strip()
    ]
    protected = [(row, label) for row, label in labeled if (row, label) not in classified]
    stats.protected = len(protected)
    protected_important = sum(1 for _, label in protected if label == "important")

    groups = group_rows_by_sender([row for row, _ in classified])
    stats.groups = len(groups)
    verdicts, errors = classify_groups(cfg, groups, chat=chat)
    stats.calls = len(groups) * len(cfg.models)
    stats.errors = errors

    samples = []
    for row, label in classified:
        key = str(row.get("from_addr") or "") or "(adresse inconnue)"
        samples.append(
            (
                label,
                verdicts.get(key, {}).get(cfg.models[0]),
                verdicts.get(key, {}).get(cfg.models[1]),
            )
        )

    stats.digests = fetch_model_digests(cfg) if digests is None else dict(digests)
    stats.matrix = evaluate_thresholds(samples, SWEEP_THRESHOLDS)
    stats.retained = retain_threshold(stats.matrix, cfg.confidence, SWEEP_THRESHOLDS)
    if stats.retained not in stats.matrix:
        stats.matrix[stats.retained] = evaluate_thresholds(samples, (stats.retained,))[
            stats.retained
        ]
    retained_stats = stats.matrix[stats.retained]
    stats.accepted = retained_stats.fn == 0
    stats.missing_important = [
        row
        for (row, _), (label, verdict_a, verdict_b) in zip(classified, samples)
        if label == "important"
        and combine_verdicts(verdict_a, verdict_b, stats.retained)[0] == "NOT_IMPORTANT"
    ]

    log(
        f"eval: {stats.rows} ligne(s), {stats.labeled} labellisée(s) "
        f"(important {stats.important}, not_important {stats.not_important}, "
        f"unsure {stats.unsure_labels})"
    )
    log(
        f"eval: {stats.protected} protégé(s) par les couches déterministes "
        f"(dont {protected_important} important, hors critère modèle)"
    )
    log(
        f"eval: {len(classified)} message(s) classifiés — {stats.groups} "
        f"expéditeur(s), {stats.calls} appel(s) modèle (2 passes groupées), "
        f"{stats.errors} erreur(s)"
    )
    log("eval: balayage de seuil (NOT_IMPORTANT = les deux modèles ≥ seuil)")
    for threshold in SWEEP_THRESHOLDS:
        threshold_stats = stats.matrix[threshold]
        marker = " ← retenu" if threshold == stats.retained else ""
        log(
            f"eval:   seuil {threshold:3d} — manqués {threshold_stats.fn}, "
            f"quarantaine {threshold_stats.tn}, gardés {threshold_stats.fp}, "
            f"exactitude {threshold_stats.accuracy:.0%}{marker}"
        )
    log("eval: matrice de confusion au seuil retenu (classe positive = important)")
    log(
        f"eval:   important     — préservé {retained_stats.tp}, "
        f"manqué {retained_stats.fn}"
    )
    log(
        f"eval:   not_important — quarantaine {retained_stats.tn}, "
        f"gardé {retained_stats.fp}"
    )
    if stats.accepted:
        log(
            f"eval: critère tenu — 0 important classé NOT_IMPORTANT par les deux "
            f"modèles au seuil {stats.retained} (sur {len(classified)} ligne(s) "
            "non protégée(s))"
        )
    else:
        log_error(
            f"eval: critère NON tenu — {len(stats.missing_important)} important(s) "
            f"classé(s) NOT_IMPORTANT par les deux modèles au seuil {stats.retained}"
        )
        for row in stats.missing_important[:20]:
            log_error(
                f"eval:   {row.get('msgid', '?')} — "
                f"{str(row.get('subject') or '')[:80]}"
            )

    if args.dry_run:
        log("eval: dry-run — aucune évaluation enregistrée")
        return stats

    set_meta(conn, "eval_at", timestamp)
    set_meta(conn, "eval_threshold", stats.retained)
    set_meta(conn, "eval_models", json.dumps(list(cfg.models), ensure_ascii=False))
    set_meta(conn, "eval_digests", json.dumps(stats.digests, ensure_ascii=False))
    set_meta(
        conn,
        "eval_acceptance",
        json.dumps(
            {
                "csv": str(csv_path),
                "rows": stats.rows,
                "labeled": stats.labeled,
                "important": stats.important,
                "not_important": stats.not_important,
                "unsure": stats.unsure_labels,
                "protected": stats.protected,
                "threshold": stats.retained,
                "fn": retained_stats.fn,
                "tn": retained_stats.tn,
                "fp": retained_stats.fp,
                "accepted": stats.accepted,
            },
            ensure_ascii=False,
        ),
    )
    if stats.accepted:
        stats.recomputed = recompute_decisions(conn, stats.retained)
        if stats.recomputed:
            log(f"eval: {stats.recomputed} décision(s) recalculée(s) au seuil retenu")
    return stats


def phase_classify(cfg: Config, args: argparse.Namespace, conn: sqlite3.Connection) -> int:
    run_classify(cfg, args, conn)
    return 0


def phase_sample(cfg: Config, args: argparse.Namespace, conn: sqlite3.Connection) -> int:
    return run_sample(cfg, args, conn)


def phase_eval(cfg: Config, args: argparse.Namespace, conn: sqlite3.Connection) -> int:
    run_eval(cfg, args, conn)
    return 0


# ---------------------------------------------------------------------------
# Phase apply (quarantaine : label puis sortie d'inbox)
# ---------------------------------------------------------------------------

APPLY_ACTION = "quarantine"
INBOX_LABEL = "\\Inbox"


@dataclasses.dataclass(frozen=True)
class ApplyCandidate:
    msgid: str
    uid: int
    uidvalidity: int | None
    from_addr: str
    from_name: str
    subject: str
    has_pdf: bool


@dataclasses.dataclass
class ApplyStats:
    candidates: int = 0
    quarantined: int = 0
    skipped: int = 0
    errors: int = 0
    dry_run: bool = False
    reasons: dict[str, int] = dataclasses.field(default_factory=dict)

    def account_skip(self, reason: str) -> None:
        self.skipped += 1
        self.reasons[reason] = self.reasons.get(reason, 0) + 1


def load_apply_candidates(
    conn: sqlite3.Connection,
    *,
    limit: int = 0,
    msgid: str | None = None,
    categories: tuple[str, ...] = (),
) -> list[ApplyCandidate]:
    """Candidats à quarantiner, ordonnés par `msgid`.

    `--force-msgid` (réservé aux tests) restreint la sélection à un message et
    court-circuite l'exigence de décision NOT_IMPORTANT, mais jamais les
    protections (`protected = 0`) ni l'état déjà traité (`action IS NULL`).
    `categories` ajoute les messages des onglets Gmail ciblés, même si le
    modèle les avait vus IMPORTANT (règle utilisateur, protections inchangées).
    """
    filters = ["protected = 0", "action IS NULL"]
    params: list = []
    if msgid:
        filters.append("msgid = ?")
        params.append(str(msgid))
    elif categories:
        placeholders = ", ".join("?" for _ in categories)
        filters.append(
            f"(decision = 'NOT_IMPORTANT' OR gmail_category IN ({placeholders}))"
        )
        params.extend(categories)
    else:
        filters.append("decision = 'NOT_IMPORTANT'")
    query = (
        "SELECT msgid, uid, uidvalidity, from_addr, from_name, subject, has_pdf "
        "FROM messages WHERE " + " AND ".join(filters) + " ORDER BY msgid"
    )
    if limit and limit > 0:
        query += " LIMIT ?"
        params.append(int(limit))
    return [
        ApplyCandidate(
            msgid=str(row["msgid"]),
            uid=int(row["uid"] or 0),
            uidvalidity=row["uidvalidity"],
            from_addr=str(row["from_addr"] or ""),
            from_name=str(row["from_name"] or ""),
            subject=str(row["subject"] or ""),
            has_pdf=bool(row["has_pdf"]),
        )
        for row in conn.execute(query, tuple(params))
    ]


def ascii_label(label: str) -> str:
    """Le label de quarantaine doit rester ASCII (pas de modified-UTF-7 IMAP)."""
    try:
        label.encode("ascii")
    except UnicodeEncodeError as exc:
        raise ConfigError(
            f"label de quarantaine non ASCII {label!r} — utiliser un label ASCII"
        ) from exc
    return label


def search_msgid(client, msgid: str, *, sleep=time.sleep) -> list[int]:
    return _search(client, "X-GM-MSGID", str(msgid), sleep=sleep)


def store_label(client, uid: int, label: str, *, add: bool, sleep=time.sleep) -> None:
    """`UID STORE` d'un label, en une commande : `+X-GM-LABELS ("…")`."""
    operation = "+X-GM-LABELS" if add else "-X-GM-LABELS"
    argument = f"({_imap_quote(label)})"
    typ, data = with_backoff(
        lambda: client.uid("STORE", str(uid), operation, argument), sleep=sleep
    )
    if typ != "OK":
        raise GmailCleanupError(
            f"STORE {operation} {label!r} refusé pour l'UID {uid}: {data!r}"
        )


def fetch_uid(client, uid: int, items: str, *, sleep=time.sleep) -> FetchItem | None:
    """Re-fetch d'un UID précis ; `None` si le message a disparu entre-temps."""
    typ, data = with_backoff(lambda: client.uid("FETCH", str(uid), items), sleep=sleep)
    if typ != "OK":
        raise GmailCleanupError(f"FETCH UID {uid} refusé: {data!r}")
    parsed = parse_fetch_response(data)
    return parsed[0] if len(parsed) == 1 else None


def _protection_after_fetch(
    item: FetchItem,
    candidate: ApplyCandidate,
    whitelist: Whitelist,
    sent_threads: set[str],
    protected_senders: dict[str, str],
) -> str | None:
    record = build_scan_records([item])[0]
    layer = protection_layer(record, whitelist, sent_threads, protected_senders)
    if layer is None and candidate.has_pdf and whitelist.protect_pdf:
        return "pdf"
    return layer


def run_apply(
    cfg: Config,
    args: argparse.Namespace,
    conn: sqlite3.Connection,
    client,
    *,
    sleep=time.sleep,
    now: int | None = None,
) -> ApplyStats:
    """Quarantaine idempotente, une transaction SQLite par message.

    Invariants anti-TOCTOU : `UIDVALIDITY` du dossier comparée à celle du scan,
    UID re-résolu par `X-GM-MSGID` (0 ou >1 résultat → rien), protections et
    labels relus juste avant l'action, puis re-fetch de confirmation. Un `^C`
    entre le STORE et le commit laisse le message non marqué : le run suivant
    ré-applique les mêmes STORE (idempotents), sans doublon.
    """
    timestamp = int(time.time()) if now is None else int(now)
    label = ascii_label(cfg.label)
    stats = ApplyStats(dry_run=bool(args.dry_run))
    candidates = load_apply_candidates(
        conn,
        limit=cfg.limit_for("apply"),
        msgid=args.force_msgid,
        categories=cfg.delete_categories,
    )
    stats.candidates = len(candidates)
    if not candidates:
        log("apply: aucun candidat — rien à quarantiner")
        return stats

    special_use = resolve_special_use(client)
    info = select_mailbox(
        client, special_use["\\All"], readonly=stats.dry_run, sleep=sleep
    )
    whitelist = load_whitelist(cfg)
    sent_threads = load_sent_threads(conn)
    protected_senders = load_protected_senders(conn)
    log(
        f"apply: {stats.candidates} candidat(s) — dossier {info.mailbox!r}, "
        f"UIDVALIDITY {info.uidvalidity}"
    )

    for candidate in candidates:
        if candidate.uidvalidity != info.uidvalidity:
            stats.account_skip("uidvalidity")
            log(
                f"apply: {candidate.msgid} ignoré — UIDVALIDITY "
                f"{candidate.uidvalidity} ≠ {info.uidvalidity}"
            )
            continue
        matches = search_msgid(client, candidate.msgid, sleep=sleep)
        if len(matches) != 1:
            reason = "introuvable" if not matches else "multiple"
            stats.account_skip(reason)
            log(
                f"apply: {candidate.msgid} ignoré — re-résolution {reason} "
                f"({len(matches)} résultat(s))"
            )
            continue
        uid = matches[0]
        item = fetch_uid(client, uid, APPLY_FETCH_ITEMS, sleep=sleep)
        if item is None:
            stats.account_skip("introuvable")
            log(f"apply: {candidate.msgid} ignoré — FETCH sans réponse (UID {uid})")
            continue
        layer = _protection_after_fetch(
            item, candidate, whitelist, sent_threads, protected_senders
        )
        if layer is not None:
            stats.account_skip(f"protégé:{layer}")
            log(
                f"apply: {candidate.msgid} ignoré — protégé par {layer} "
                "(re-vérification)"
            )
            continue

        if stats.dry_run:
            stats.quarantined += 1
            log(
                f"apply: {candidate.msgid} serait mis en quarantaine "
                f"(UID {uid}) — dry-run"
            )
            continue

        store_label(client, uid, label, add=True, sleep=sleep)
        store_label(client, uid, INBOX_LABEL, add=False, sleep=sleep)
        verified = fetch_uid(client, uid, APPLY_FETCH_ITEMS, sleep=sleep)
        labels = tuple(verified.labels) if verified is not None else ()
        if label not in labels or INBOX_LABEL in labels:
            stats.errors += 1
            log_error(
                f"apply: {candidate.msgid} — vérification post-action échouée "
                f"(labels {labels!r}) ; état local non marqué, reprise possible"
            )
            continue
        with conn:
            conn.execute(
                "UPDATE messages SET action = ?, action_at = ?, uid = ?, "
                "uidvalidity = ?, labels = ?, last_checked = ? "
                "WHERE msgid = ? AND action IS NULL",
                (
                    APPLY_ACTION,
                    timestamp,
                    uid,
                    info.uidvalidity,
                    json.dumps(list(labels), ensure_ascii=False),
                    timestamp,
                    candidate.msgid,
                ),
            )
        stats.quarantined += 1
        log(f"apply: {candidate.msgid} mis en quarantaine (UID {uid}, label {label!r})")

    details = ", ".join(
        f"{reason}={count}" for reason, count in sorted(stats.reasons.items())
    )
    log(
        f"apply: {stats.candidates} candidat(s) — {stats.quarantined} mis en "
        f"quarantaine, {stats.skipped} ignoré(s)" + (f" ({details})" if details else "")
    )
    if stats.errors:
        log_error(
            f"apply: {stats.errors} vérification(s) post-action en échec "
            "(messages non marqués, à reprendre)"
        )
    if stats.dry_run:
        log("apply: dry-run — aucune modification (ni Gmail ni état)")
    return stats


def phase_apply(cfg: Config, args: argparse.Namespace, conn: sqlite3.Connection) -> int:
    password = read_secret(cfg.secret_path)
    client = open_imap(cfg, password)
    try:
        run_apply(cfg, args, conn, client)
    finally:
        close_imap(client)
    return 0


# ---------------------------------------------------------------------------
# Archive .eml avant purge
# ---------------------------------------------------------------------------

# Message complet relu en lecture seule : `BODY.PEEK[]` ne pose pas \Seen.
ARCHIVE_FETCH_ITEMS = "(UID BODY.PEEK[])"
ARCHIVE_SUFFIX = ".eml.gz"
ARCHIVE_TMP_SUFFIX = ".part"


class ArchiveError(GmailCleanupError):
    """Archive .eml absente, incomplète ou incohérente : purge refusée."""


@dataclasses.dataclass(frozen=True)
class ArchiveResult:
    path: Path
    size: int
    created: bool


def archive_path(cfg: Config, msgid) -> Path:
    """Chemin `<archive_dir>/<X-GM-MSGID>.eml.gz` (msgid strictement numérique)."""
    name = str(msgid)
    if not name.isdigit():
        raise ArchiveError(f"X-GM-MSGID inattendu {name!r} — archive refusée")
    return cfg.archive_dir / f"{name}{ARCHIVE_SUFFIX}"


def read_archive(path) -> bytes | None:
    """Contenu décompressé, ou `None` si l'archive est absente ou tronquée."""
    try:
        with gzip.open(Path(path), "rb") as handle:
            return handle.read()
    except (OSError, EOFError, zlib.error):
        return None


def verify_archive(path, expected: bytes | None = None) -> bool:
    """Archive lisible jusqu'au bout et, si `expected` est fourni, identique."""
    content = read_archive(path)
    if content is None:
        return False
    return expected is None or content == expected


def write_archive(path, raw: bytes) -> None:
    """Écrit l'archive en une passe atomique : fichier partiel, fsync, rename."""
    path = Path(path)
    tmp = path.with_name(path.name + ARCHIVE_TMP_SUFFIX)
    try:
        path.parent.mkdir(parents=True, exist_ok=True)
        with open(tmp, "wb") as handle:
            with gzip.GzipFile(filename="", mode="wb", fileobj=handle, mtime=0) as stream:
                stream.write(raw)
            handle.flush()
            os.fsync(handle.fileno())
        if read_archive(tmp) != raw:
            raise ArchiveError(f"archive {tmp} incomplète après écriture")
        os.replace(tmp, path)
    except OSError as exc:
        raise ArchiveError(f"écriture de l'archive {path} impossible: {exc}") from exc
    finally:
        try:
            tmp.unlink()
        except OSError:
            pass


def archive_message(cfg: Config, msgid, raw: bytes) -> ArchiveResult:
    """Archive idempotente d'un message, refus si l'archive existante diffère.

    Une archive conforme n'est jamais réécrite ; une archive présente mais
    illisible, tronquée ou d'un autre contenu lève `ArchiveError` (purge
    refusée, pas de réparation silencieuse).
    """
    path = archive_path(cfg, msgid)
    if path.exists():
        if not verify_archive(path, raw):
            raise ArchiveError(f"archive {path} incomplète ou incohérente — purge refusée")
        return ArchiveResult(path=path, size=len(raw), created=False)
    write_archive(path, raw)
    if not verify_archive(path, raw):
        raise ArchiveError(f"archive {path} invérifiable après écriture — purge refusée")
    return ArchiveResult(path=path, size=len(raw), created=True)


def check_archive(cfg: Config, msgid) -> Path:
    """Archive existante et complète, sinon `ArchiveError` (purge refusée)."""
    path = archive_path(cfg, msgid)
    if not verify_archive(path):
        raise ArchiveError(f"archive {path} absente ou incomplète — purge refusée")
    return path


def fetch_raw_message(client, uid: int, *, sleep=time.sleep) -> bytes:
    """Message complet en lecture seule (`BODY.PEEK[]`, sans poser \\Seen)."""
    item = fetch_uid(client, uid, ARCHIVE_FETCH_ITEMS, sleep=sleep)
    if item is None:
        raise GmailCleanupError(f"FETCH BODY.PEEK[] sans réponse pour l'UID {uid}")
    return item.header


def archive_for_purge(
    cfg: Config, client, msgid, uid: int, *, sleep=time.sleep
) -> Path | None:
    """Archive vérifiée d'un message juste avant purge, sinon `None`.

    Récupère le message complet en lecture seule puis l'archive de façon
    idempotente. Toute erreur (msgid invalide, FETCH impossible, écriture ou
    vérification en échec) est journalisée et renvoie `None` : l'appelant doit
    alors refuser la purge du message.
    """
    try:
        raw = fetch_raw_message(client, uid, sleep=sleep)
        return archive_message(cfg, msgid, raw).path
    except GmailCleanupError as exc:
        log_error(f"purge: {msgid} refusé — archive .eml: {exc}")
        return None


# ---------------------------------------------------------------------------
# Phase purge (corbeille Gmail par label système \Trash)
# ---------------------------------------------------------------------------

PURGE_ACTION = "purged"
TRASH_LABEL = "\\Trash"
PURGE_DELAY_SECONDS = 86400


@dataclasses.dataclass(frozen=True)
class PurgeCandidate:
    msgid: str
    uid: int
    uidvalidity: int | None
    from_addr: str
    from_name: str
    subject: str
    has_pdf: bool
    action_at: int | None


@dataclasses.dataclass
class PurgeStats:
    candidates: int = 0
    purged: int = 0
    rescued: int = 0
    adopted: int = 0
    skipped: int = 0
    errors: int = 0
    dry_run: bool = False
    reasons: dict[str, int] = dataclasses.field(default_factory=dict)

    def account_skip(self, reason: str) -> None:
        self.skipped += 1
        self.reasons[reason] = self.reasons.get(reason, 0) + 1


def load_purge_candidates(
    conn: sqlite3.Connection, *, delay_days: int, now: int, limit: int = 0
) -> list[PurgeCandidate]:
    """Quarantainés depuis au moins `delay_days`, ni rescapés ni déjà purgés."""
    cutoff = int(now) - max(0, int(delay_days)) * PURGE_DELAY_SECONDS
    query = (
        "SELECT msgid, uid, uidvalidity, from_addr, from_name, subject, has_pdf, "
        "action_at FROM messages WHERE action = ? AND purged_at IS NULL "
        "AND rescued = 0 AND action_at IS NOT NULL AND action_at <= ? "
        "ORDER BY action_at, msgid"
    )
    params: list = [APPLY_ACTION, cutoff]
    if limit and limit > 0:
        query += " LIMIT ?"
        params.append(int(limit))
    return [
        PurgeCandidate(
            msgid=str(row["msgid"]),
            uid=int(row["uid"] or 0),
            uidvalidity=row["uidvalidity"],
            from_addr=str(row["from_addr"] or ""),
            from_name=str(row["from_name"] or ""),
            subject=str(row["subject"] or ""),
            has_pdf=bool(row["has_pdf"]),
            action_at=row["action_at"],
        )
        for row in conn.execute(query, tuple(params))
    ]


def search_labeled(client, label: str, *, sleep=time.sleep) -> list[int]:
    """UID des messages portant `label`, via la recherche Gmail `label:`."""
    return _search(client, "X-GM-RAW", _imap_quote(f"label:{label}"), sleep=sleep)


def store_adopted_batch(
    conn: sqlite3.Connection,
    records: list[ScanRecord],
    uidvalidity: int | None,
    now: int,
) -> None:
    """Insère en quarantaine les messages labellisés hors base, délai relancé."""
    rows = [
        (
            record.msgid,
            record.threadid,
            record.uid,
            uidvalidity,
            record.internaldate,
            record.from_addr,
            record.from_name,
            record.subject,
            record.size,
            json.dumps(list(record.labels), ensure_ascii=False),
            0,
            0,
            None,
            now,
            now,
            None,
        )
        for record in records
    ]
    with conn:
        conn.executemany(MESSAGE_UPSERT, rows)
        conn.executemany(
            "UPDATE messages SET action = ?, action_at = ?, rescued = 0, "
            "purged_at = NULL, last_checked = ? WHERE msgid = ?",
            [(APPLY_ACTION, now, now, record.msgid) for record in records],
        )


def adopt_labeled_orphans(
    cfg: Config,
    conn: sqlite3.Connection,
    client,
    uidvalidity: int | None,
    *,
    sleep=time.sleep,
    now: int | None = None,
    dry_run: bool = False,
) -> int:
    """Adopte les messages labellisés absents de la base, délai de purge relancé.

    L'idempotence inter-machines repose sur le label Gmail : un message
    quarantiné ailleurs (ou à la main) ne doit jamais être purgé avant d'avoir
    observé le délai complet — l'adoption repousse `action_at` à maintenant.
    """
    label = ascii_label(cfg.label)
    uids = search_labeled(client, label, sleep=sleep)
    if not uids:
        return 0
    items: list[FetchItem] = []
    for batch in _batches(uids, IMAP_BATCH):
        batch_items, _ = fetch_items(client, batch, SCAN_FETCH_ITEMS, sleep=sleep)
        items.extend(batch_items)
    known = {str(row["msgid"]) for row in conn.execute("SELECT msgid FROM messages")}
    orphans = [
        record for record in build_scan_records(items) if record.msgid not in known
    ]
    if not orphans:
        return 0
    if dry_run:
        for record in orphans:
            log(
                f"purge: {record.msgid} serait adopté (label {label!r} hors base) "
                "— dry-run"
            )
        return len(orphans)
    timestamp = int(time.time()) if now is None else int(now)
    store_adopted_batch(conn, orphans, uidvalidity, timestamp)
    for record in orphans:
        log(f"purge: {record.msgid} adopté (label {label!r} hors base, délai relancé)")
    return len(orphans)


def trash_matches(
    client, special_use: dict, msgid: str, *, readonly: bool, sleep=time.sleep
) -> list[int]:
    """Résultats `X-GM-MSGID` dans `\\Trash`, puis retour au dossier `\\All`."""
    select_mailbox(client, special_use["\\Trash"], readonly=True, sleep=sleep)
    matches = search_msgid(client, msgid, sleep=sleep)
    select_mailbox(client, special_use["\\All"], readonly=readonly, sleep=sleep)
    return matches


def verify_purged(
    client, special_use: dict, msgid: str, *, readonly: bool, sleep=time.sleep
) -> bool:
    """Présent exactement une fois dans `\\Trash` et absent d'`\\All`."""
    trash = trash_matches(client, special_use, msgid, readonly=readonly, sleep=sleep)
    remaining = search_msgid(client, msgid, sleep=sleep)
    return len(trash) == 1 and not remaining


def archive_verified(cfg: Config, msgid: str) -> bool:
    """Archive `.eml.gz` existante et complète (purge refusée sinon)."""
    try:
        check_archive(cfg, msgid)
    except ArchiveError:
        return False
    return True


def mark_purged(conn: sqlite3.Connection, msgid: str, now: int) -> None:
    with conn:
        conn.execute(
            "UPDATE messages SET action = ?, purged_at = ?, last_checked = ? "
            "WHERE msgid = ? AND purged_at IS NULL",
            (PURGE_ACTION, now, now, msgid),
        )


def mark_rescued(conn: sqlite3.Connection, msgid: str, now: int) -> None:
    with conn:
        conn.execute(
            "UPDATE messages SET rescued = 1, last_checked = ? "
            "WHERE msgid = ? AND rescued = 0",
            (now, msgid),
        )


def run_purge(
    cfg: Config,
    args: argparse.Namespace,
    conn: sqlite3.Connection,
    client,
    *,
    sleep=time.sleep,
    now: int | None = None,
) -> PurgeStats:
    """Envoie les quarantainés vers `\\Trash` par label, sans `COPY` ni `EXPUNGE`.

    Garde-fous : un label de quarantaine retiré marque `rescued` (plus jamais
    purgé) ; les messages labellisés absents de la base sont adoptés avec délai
    relancé ; l'archive `.eml` est créée/vérifiée avant toute action ; après le
    STORE, le message doit être présent une fois dans `\\Trash` et absent
    d'`\\All`, sinon rien n'est enregistré (reprise possible au run suivant).
    """
    timestamp = int(time.time()) if now is None else int(now)
    label = ascii_label(cfg.label)
    stats = PurgeStats(dry_run=bool(args.dry_run))

    special_use = resolve_special_use(client)
    all_mailbox = special_use["\\All"]
    info = select_mailbox(client, all_mailbox, readonly=stats.dry_run, sleep=sleep)
    candidates = load_purge_candidates(
        conn,
        delay_days=cfg.purge_delay_days,
        now=timestamp,
        limit=cfg.limit_for("purge"),
    )
    stats.candidates = len(candidates)
    log(
        f"purge: {stats.candidates} candidat(s) — délai {cfg.purge_delay_days} j, "
        f"dossier {info.mailbox!r}, UIDVALIDITY {info.uidvalidity}"
    )

    # Les candidats sont figés avant l'adoption : un orphelin labellisé adopté
    # dans ce run ne peut jamais être purgé avant le prochain (délai relancé).
    stats.adopted = adopt_labeled_orphans(
        cfg,
        conn,
        client,
        info.uidvalidity,
        sleep=sleep,
        now=timestamp,
        dry_run=stats.dry_run,
    )

    if not candidates:
        log("purge: aucun candidat éligible — rien à purger")
        return stats

    for candidate in candidates:
        if candidate.uidvalidity != info.uidvalidity:
            stats.account_skip("uidvalidity")
            log(
                f"purge: {candidate.msgid} ignoré — UIDVALIDITY "
                f"{candidate.uidvalidity} ≠ {info.uidvalidity}"
            )
            continue
        matches = search_msgid(client, candidate.msgid, sleep=sleep)
        if not matches:
            # Absent d'\All : soit déjà déplacé par un run interrompu (archive
            # et label \Trash le prouvent), soit disparu — rien par défaut.
            recovered = trash_matches(
                client, special_use, candidate.msgid, readonly=stats.dry_run, sleep=sleep
            )
            if len(recovered) == 1:
                if stats.dry_run:
                    stats.purged += 1
                    log(f"purge: {candidate.msgid} déjà dans \\Trash — dry-run")
                    continue
                if archive_verified(cfg, candidate.msgid):
                    mark_purged(conn, candidate.msgid, timestamp)
                    stats.purged += 1
                    log(
                        f"purge: {candidate.msgid} déjà dans \\Trash (reprise) — "
                        "état enregistré"
                    )
                else:
                    stats.account_skip("archive")
                    log_error(
                        f"purge: {candidate.msgid} dans \\Trash sans archive vérifiée "
                        "— état non enregistré, alerte"
                    )
                continue
            stats.account_skip("introuvable")
            log_error(
                f"purge: {candidate.msgid} absent d'\\All et non confirmé dans "
                f"\\Trash ({len(recovered)} résultat(s)) — rien fait, alerte"
            )
            continue
        if len(matches) > 1:
            stats.account_skip("multiple")
            log_error(
                f"purge: {candidate.msgid} résolu {len(matches)} fois dans \\All — "
                "rien fait, alerte"
            )
            continue
        uid = matches[0]
        item = fetch_uid(client, uid, APPLY_FETCH_ITEMS, sleep=sleep)
        if item is None:
            stats.account_skip("introuvable")
            log_error(
                f"purge: {candidate.msgid} sans réponse FETCH (UID {uid}) — rien fait"
            )
            continue
        if label not in item.labels:
            if not stats.dry_run:
                mark_rescued(conn, candidate.msgid, timestamp)
            stats.rescued += 1
            log(
                f"purge: {candidate.msgid} rescapé — label {label!r} retiré, "
                "plus jamais purgé"
            )
            continue
        if stats.dry_run:
            stats.purged += 1
            log(
                f"purge: {candidate.msgid} serait envoyé dans \\Trash (UID {uid}) "
                "— dry-run"
            )
            continue
        if archive_for_purge(cfg, client, candidate.msgid, uid, sleep=sleep) is None:
            stats.errors += 1
            continue
        store_label(client, uid, TRASH_LABEL, add=True, sleep=sleep)
        if not verify_purged(
            client, special_use, candidate.msgid, readonly=False, sleep=sleep
        ):
            stats.errors += 1
            log_error(
                f"purge: {candidate.msgid} — vérification post-action échouée "
                "(absent de \\Trash ou encore dans \\All) ; état local non marqué, "
                "reprise possible — alerte"
            )
            continue
        mark_purged(conn, candidate.msgid, timestamp)
        stats.purged += 1
        log(f"purge: {candidate.msgid} envoyé dans \\Trash (UID {uid})")

    details = ", ".join(
        f"{reason}={count}" for reason, count in sorted(stats.reasons.items())
    )
    log(
        f"purge: {stats.candidates} candidat(s) — {stats.purged} purgé(s), "
        f"{stats.rescued} rescapé(s), {stats.adopted} adopté(s), "
        f"{stats.skipped} ignoré(s)" + (f" ({details})" if details else "")
    )
    if stats.errors:
        log_error(
            f"purge: {stats.errors} vérification(s) post-action en échec "
            "(messages non marqués, à reprendre)"
        )
    if stats.dry_run:
        log("purge: dry-run — aucune modification (ni Gmail ni état)")
    return stats


def phase_purge(cfg: Config, args: argparse.Namespace, conn: sqlite3.Connection) -> int:
    password = read_secret(cfg.secret_path)
    client = open_imap(cfg, password)
    try:
        run_purge(cfg, args, conn, client)
    finally:
        close_imap(client)
    return 0


# ---------------------------------------------------------------------------
# Phase rescue (stub de l'étape suivante)
# ---------------------------------------------------------------------------


def phase_rescue(cfg: Config, args: argparse.Namespace, conn: sqlite3.Connection) -> int:
    mode = " (dry-run)" if args.dry_run else ""
    log(f"phase rescue{mode}: squelette en place, implémentation à l'étape suivante")
    return 0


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
            acceptance = load_eval_record(conn)
            if acceptance:
                critere = "tenu" if acceptance.get("accepted") else "NON tenu"
                print(
                    f"éval         : seuil {acceptance.get('threshold', '?')}, "
                    f"critère {critere} ({acceptance.get('fn', 0)} important manqué(s)), "
                    f"{acceptance.get('labeled', 0)} ligne(s) labellisée(s)"
                )
        finally:
            conn.close()
    except sqlite3.Error as exc:
        log_error(f"lecture de la base impossible: {exc}")
        return 1
    return 0


def cmd_whitelist_list(cfg: Config) -> int:
    whitelist = load_whitelist(cfg)
    state = "activée" if whitelist.protect_pdf else "désactivée"
    print(f"whitelist : {len(whitelist.entries)} entrée(s), couche pdf {state}")
    for index, (layer, entries) in enumerate(whitelist.by_layer(), start=1):
        source = ""
        if layer == "nix":
            source = f" — {cfg.nix_whitelist_path}"
        elif layer == "overlay":
            source = f" — {cfg.whitelist_dir}"
        print(
            f"couche {index} ({WHITELIST_LAYER_LABELS[layer]}{source}) : "
            f"{len(entries)} entrée(s)"
        )
        for entry in entries:
            print(f"  {entry.kind}:{entry.value}")
    print(f"couche 4 (pdf, {state}) : toute pièce {PDF_TYPE} protège le message")
    return 0


def cmd_whitelist_add(cfg: Config, args: argparse.Namespace) -> int:
    if args.domain is not None:
        kind, value = "domain", args.domain
    elif args.sender is not None:
        kind, value = "sender", args.sender
    else:
        kind, value = "regex", args.regex
    entry = _make_entry(kind, value, "overlay", "nouvelle entrée")
    if entry is None:
        raise ConfigError("entrée whitelist vide")
    for known in load_whitelist(cfg).entries:
        if known.layer == "overlay" and known.kind == kind and known.value == entry.value:
            log(f"déjà présent ({known.source}) : {kind}:{entry.value}")
            return 0
    target = cfg.whitelist_dir / "local.txt"
    try:
        cfg.whitelist_dir.mkdir(parents=True, exist_ok=True)
        with open(target, "a", encoding="utf-8") as handle:
            handle.write(f"{kind}:{entry.value}\n")
    except OSError as exc:
        raise GmailCleanupError(f"écriture impossible dans {target}: {exc}") from exc
    log(f"ajouté à {target} : {kind}:{entry.value}")
    return 0


def cmd_whitelist_test(cfg: Config, args: argparse.Namespace) -> int:
    path = Path(args.file)
    try:
        raw = path.read_bytes()
    except OSError as exc:
        raise GmailCleanupError(f"lecture impossible de {path}: {exc}") from exc
    facts = analyze_message(raw)
    match = load_whitelist(cfg).evaluate(
        from_addr=facts.from_addr,
        from_name=facts.from_name,
        subject=facts.subject,
        has_pdf=facts.has_pdf,
    )
    sender = f"{facts.from_name} <{facts.from_addr}>" if facts.from_name else facts.from_addr
    print(f"fichier : {path}")
    print(f"de      : {sender}")
    print(f"sujet   : {facts.subject}")
    pdf = "oui" if facts.has_pdf else "non"
    print(f"corps   : {len(facts.body)} caractère(s), pièce pdf : {pdf}")
    if match is None:
        print("verdict : non protégé (candidat)")
    else:
        layer = WHITELIST_LAYER_LABELS.get(match.layer, match.layer)
        print(f"verdict : protégé par la couche {layer} ({match.kind}:{match.value})")
    return 0


def cmd_whitelist(cfg: Config, args: argparse.Namespace) -> int:
    if args.whitelist_command == "list":
        return cmd_whitelist_list(cfg)
    if args.whitelist_command == "add":
        return cmd_whitelist_add(cfg, args)
    if args.whitelist_command == "test":
        return cmd_whitelist_test(cfg, args)
    raise ConfigError(f"action whitelist inconnue: {args.whitelist_command}")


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
    """Ouvre la base migrée (sous verrou si la phase écrit) puis dispatch.

    Toute mutation réelle (`apply`/`purge`) est refusée si l'évaluation des
    modèles est absente, non tenue, ou si un digest a changé depuis.
    """
    conn = open_db(cfg)
    try:
        if args.command in MUTATING_COMMANDS and not args.dry_run:
            check_mutation_allowed(conn, cfg)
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

    scan = sub.add_parser(
        "scan", parents=[common], help="recense les messages (âge borné par GMAIL_CLEANUP_MIN_AGE_DAYS, 0 = toute la boîte)"
    )
    scan.add_argument(
        "--max-bytes",
        type=int,
        default=None,
        metavar="OCTETS",
        help="budget d'octets lus par run (0 = illimité ; défaut selon l'hôte)",
    )
    sub.add_parser("classify", parents=[common], help="classe les candidats via Ollama")
    sub.add_parser(
        "apply",
        parents=[common],
        help="met en quarantaine les NOT_IMPORTANT confirmés et les catégories ciblées",
    )
    sub.add_parser("purge", parents=[common], help="envoie les quarantainés vers la corbeille")
    sub.add_parser("status", parents=[common], help="affiche l'état local")

    sample = sub.add_parser("sample", parents=[common], help="échantillonne des messages pour l'éval")
    sample.add_argument("--n", type=int, default=150, help="taille de l'échantillon (défaut : 150)")
    sample.add_argument(
        "--out",
        default="eval.csv",
        metavar="CSV",
        help="fichier de sortie (relatif : dans le state dir)",
    )
    sample.add_argument(
        "--seed", type=int, default=None, help="graine du tirage (reproductibilité)"
    )

    evaluate = sub.add_parser("eval", parents=[common], help="évalue les verdicts contre un CSV labellisé")
    evaluate.add_argument(
        "--csv",
        default="eval.csv",
        metavar="CSV",
        help="CSV labellisé (relatif : cherché dans le state dir)",
    )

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
    except MutationBlocked as exc:
        # État attendu (gate fail-closed) : le run n'est pas en panne. Le
        # code 75 est reconnu par runPhases, qui le convertit en succès +
        # métrique au lieu de laisser l'unité failed jusqu'au prochain timer.
        log_warning(f"mutation bloquée: {exc}")
        return 75
    except GmailCleanupError as exc:
        log_error(str(exc))
        return 1


def main() -> None:
    sys.exit(run())


if __name__ == "__main__":
    main()
