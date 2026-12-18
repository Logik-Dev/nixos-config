#!/usr/bin/env python3
"""Outillage du workflow security-fix (spec S-0008).

Stdlib uniquement (Python 3.9+). Les sous-commandes pures sont testées par
scripts/tests/test_security_fix.py : normalisation des issues candidates,
filtre anti-spam, extraction/validation du plan de triage, extraction des
ancrages OSV, et rendu des commentaires/PR (texte borné et échappé).
"""

import argparse
import hashlib
import json
import re
import sys
from datetime import date, datetime
from pathlib import Path

MIN_DAYS_BEFORE_RETRY = 7
MAX_TITLE = 300
MAX_BODY = 4000
MAX_LABEL = 50
MAX_LABELS = 20
MAX_FIELD = 600
MAX_GROUP = 10

ALLOWED_SEVERITIES = {"critical", "high", "medium", "low"}
ALLOWED_ACTIONS = {"fix", "none"}
CARGO_LOCK = "modules/features/tools/Cargo.lock"
TRUSTED_MARKER_LOGIN = "github-actions[bot]"
TRUSTED_MARKER_TYPE = "Bot"

DIAGNOSTIC_MARKER_RE = re.compile(r"<!--\s*security-fix-diagnostic:([0-9a-f]{16})\s*-->")
FAILED_MARKER_RE = re.compile(r"<!--\s*security-fix-failed:([0-9a-f]{16}):(\d{4}-\d{2}-\d{2})\s*-->")
ANCHOR_RE = re.compile(r"^\s*-\s*\*\*Ancrage\*\*\s*:\s*`([^`]+)`\s*$", re.MULTILINE)
RULE_RE = re.compile(r"^\s*-\s*\*\*Règle\*\*\s*:\s*`([^`]+)`\s*$", re.MULTILINE)
FENCE_RE = re.compile(r"```(?:json)?\s*\n(.*?)```", re.DOTALL | re.IGNORECASE)
ANCHOR_PARTS_RE = re.compile(r"^(?P<path>[^:]+):(?P<name>[^@\s]+)@(?P<version>[^\s]+)$")
PACKAGE_RE = re.compile(r"^[A-Za-z0-9_-]+$")
HASH_RE = re.compile(r"^[0-9a-f]{16}$")
DATE_RE = re.compile(r"^\d{4}-\d{2}-\d{2}$")


class SecurityFixError(Exception):
    pass


def body_hash(body):
    if not isinstance(body, str):
        body = ""
    return hashlib.sha256(body.encode("utf-8")).hexdigest()[:16]


def _is_trusted_marker_author(item):
    if not isinstance(item, dict):
        return False
    user = item.get("user")
    if not isinstance(user, dict):
        return False
    return (
        user.get("login") == TRUSTED_MARKER_LOGIN
        and user.get("type") == TRUSTED_MARKER_TYPE
    )


def clean_text(value, limit):
    """Borne et neutralise un texte non fiable (HTML, marqueurs anti-spam)."""
    if not isinstance(value, str):
        value = ""
    text = value.replace("\r\n", "\n").replace("\r", "\n")
    text = "".join(ch for ch in text if ch == "\n" or ch == "\t" or ord(ch) >= 32)
    text = text.replace("<", "&lt;").replace(">", "&gt;")
    text = text.replace("security-fix-diagnostic:", "security-fix-diagnostic&#58;")
    text = text.replace("security-fix-failed:", "security-fix-failed&#58;")
    text = text.strip()
    if limit <= 0:
        return ""
    if len(text) > limit:
        text = text[: limit - 1].rstrip() + "…"
    return text


def _flatten(data):
    items = []
    if isinstance(data, list):
        for entry in data:
            items.extend(_flatten(entry))
    elif isinstance(data, dict):
        items.append(data)
    return items


def _issues_list(issues_doc):
    if isinstance(issues_doc, dict) and isinstance(issues_doc.get("issues"), list):
        return issues_doc["issues"]
    if isinstance(issues_doc, list):
        return issues_doc
    raise SecurityFixError("document d'issues invalide")


def _issue_numbers(issues_doc):
    numbers = set()
    for issue in _issues_list(issues_doc):
        if isinstance(issue, dict):
            number = issue.get("number")
            if isinstance(number, int) and not isinstance(number, bool):
                numbers.add(number)
    return numbers


def _parse_day(value):
    if isinstance(value, date):
        return value
    try:
        return datetime.strptime(str(value), "%Y-%m-%d").date()
    except ValueError:
        return None


def _labels(issue):
    raw_labels = issue.get("labels")
    if isinstance(raw_labels, dict):
        raw_labels = [raw_labels]
    names = []
    if not isinstance(raw_labels, list):
        return names
    for label in raw_labels:
        if isinstance(label, dict):
            name = label.get("name")
        else:
            name = label
        if not isinstance(name, str):
            continue
        name = clean_text(name, MAX_LABEL)
        if name and name not in names:
            names.append(name)
        if len(names) >= MAX_LABELS:
            break
    return names


def normalize_issues(raw_issues, comments_by_issue, today=None):
    if today is None:
        today = date.today()
    elif not isinstance(today, date):
        today = _parse_day(today)
        if today is None:
            raise SecurityFixError("date du jour invalide")

    comments_by_issue = comments_by_issue or {}
    normalized = []
    for issue in _flatten(raw_issues):
        if issue.get("pull_request"):
            continue
        if str(issue.get("state", "open")).lower() != "open":
            continue
        number = issue.get("number")
        if not isinstance(number, int) or isinstance(number, bool):
            continue
        raw_body = issue.get("body")
        if not isinstance(raw_body, str):
            raw_body = ""
        digest = body_hash(raw_body)

        comments = comments_by_issue.get(number)
        if comments is None:
            comments = comments_by_issue.get(str(number))
        if comments is None:
            comments = []
        comment_bodies = []
        for item in _flatten(comments):
            if not _is_trusted_marker_author(item):
                continue
            text = item.get("body")
            if isinstance(text, str):
                comment_bodies.append(text)

        if any(
            match and match.group(1) == digest
            for text in comment_bodies
            for match in DIAGNOSTIC_MARKER_RE.finditer(text)
        ):
            continue

        failed_dates = []
        for text in comment_bodies:
            for match in FAILED_MARKER_RE.finditer(text):
                if match.group(1) != digest:
                    continue
                parsed = _parse_day(match.group(2))
                if parsed is not None:
                    failed_dates.append(parsed)
        if any(0 <= (today - day).days < MIN_DAYS_BEFORE_RETRY for day in failed_dates):
            continue

        normalized.append(
            {
                "number": number,
                "title": clean_text(issue.get("title") or "", MAX_TITLE),
                "body": clean_text(raw_body, MAX_BODY),
                "labels": _labels(issue),
                "state": "open",
                "body_hash": digest,
                "failed_notified": bool(failed_dates),
            }
        )
    normalized.sort(key=lambda item: item["number"])
    return normalized


def find_failure_comment_id(comments, issue_hash):
    """Dernier commentaire d'échec de confiance portant le marqueur du corps."""
    issue_hash = _validate_hash(issue_hash)
    comment_id = None
    for item in _flatten(comments):
        if not _is_trusted_marker_author(item):
            continue
        body = item.get("body")
        if not isinstance(body, str):
            continue
        if not any(
            match.group(1) == issue_hash and _parse_day(match.group(2)) is not None
            for match in FAILED_MARKER_RE.finditer(body)
        ):
            continue
        value = item.get("id")
        if isinstance(value, int) and not isinstance(value, bool):
            comment_id = value
    return comment_id


def extract_plan(raw):
    text = raw.strip()
    candidates = []
    if text:
        candidates.append(text)
    for match in FENCE_RE.finditer(raw):
        candidates.append(match.group(1).strip())
    for candidate in reversed(candidates):
        try:
            doc = json.loads(candidate)
        except (ValueError, TypeError):
            continue
        if isinstance(doc, dict):
            return doc
    raise SecurityFixError("aucun bloc JSON de plan valide trouvé")


def _require_text(value, name, allow_empty=False):
    if not isinstance(value, str):
        raise SecurityFixError("champ %s manquant ou non textuel" % name)
    value = value.strip()
    if not allow_empty and not value:
        raise SecurityFixError("champ %s vide" % name)
    if len(value) > MAX_FIELD:
        raise SecurityFixError("champ %s trop long (%d > %d)" % (name, len(value), MAX_FIELD))
    return value


def _require_issue_number(value, candidates, field):
    if not isinstance(value, int) or isinstance(value, bool):
        raise SecurityFixError("numéro d'issue invalide dans %s" % field)
    if value not in candidates:
        raise SecurityFixError("issue #%s absente des issues candidates (%s)" % (value, field))
    return value


def _reject_unknown_keys(obj, allowed, name):
    unknown = set(obj) - allowed
    if unknown:
        raise SecurityFixError("champ(s) inconnu(s) dans %s: %s" % (name, ", ".join(sorted(unknown))))


def validate_plan(plan, issues_doc):
    if not isinstance(plan, dict):
        raise SecurityFixError("plan non objet")
    _reject_unknown_keys(plan, {"action", "group", "diagnostics"}, "plan")
    candidates = _issue_numbers(issues_doc)
    if not candidates:
        raise SecurityFixError("aucune issue candidate")

    action = plan.get("action")
    if not isinstance(action, str):
        raise SecurityFixError("action manquante")
    action = action.strip().lower()
    if action not in ALLOWED_ACTIONS:
        raise SecurityFixError("action inconnue: %s" % action)

    raw_diagnostics = plan.get("diagnostics", [])
    if not isinstance(raw_diagnostics, list):
        raise SecurityFixError("diagnostics doit être une liste")
    diagnostics = []
    seen_diag = set()
    for entry in raw_diagnostics:
        if not isinstance(entry, dict):
            raise SecurityFixError("diagnostic non objet")
        _reject_unknown_keys(entry, {"issue", "reason", "suggestion"}, "diagnostic")
        number = _require_issue_number(entry.get("issue"), candidates, "diagnostic")
        if number in seen_diag:
            raise SecurityFixError("diagnostic dupliqué pour l'issue #%s" % number)
        seen_diag.add(number)
        reason = _require_text(entry.get("reason"), "diagnostic.reason")
        if "suggestion" not in entry:
            raise SecurityFixError("champ diagnostic.suggestion manquant")
        suggestion = _require_text(entry.get("suggestion"), "diagnostic.suggestion", allow_empty=True)
        diagnostics.append({"issue": number, "reason": reason, "suggestion": suggestion})

    group = None
    raw_group = plan.get("group")
    if action == "fix":
        if not isinstance(raw_group, dict):
            raise SecurityFixError("groupe manquant pour action fix")
        _reject_unknown_keys(raw_group, {"issues", "severity", "reason"}, "group")
        numbers = raw_group.get("issues")
        if not isinstance(numbers, list) or not numbers:
            raise SecurityFixError("groupe vide ou invalide")
        if len(numbers) > MAX_GROUP:
            raise SecurityFixError("groupe trop grand (%d > %d)" % (len(numbers), MAX_GROUP))
        clean_numbers = []
        for value in numbers:
            number = _require_issue_number(value, candidates, "group.issues")
            if number in clean_numbers:
                raise SecurityFixError("issue #%s dupliquée dans le groupe" % number)
            clean_numbers.append(number)
        overlap = set(clean_numbers) & seen_diag
        if overlap:
            raise SecurityFixError(
                "issue(s) à la fois dans le groupe et en diagnostic: %s"
                % ", ".join(str(n) for n in sorted(overlap))
            )
        severity = raw_group.get("severity")
        if not isinstance(severity, str):
            raise SecurityFixError("sévérité manquante")
        severity = severity.strip().lower()
        if severity not in ALLOWED_SEVERITIES:
            raise SecurityFixError("sévérité inconnue: %s" % severity)
        reason = _require_text(raw_group.get("reason"), "group.reason")
        group = {"issues": clean_numbers, "severity": severity, "reason": reason}
    else:
        if raw_group is not None:
            if not isinstance(raw_group, dict):
                raise SecurityFixError("groupe invalide pour action none")
            _reject_unknown_keys(raw_group, {"issues", "severity", "reason"}, "group")
            if raw_group.get("issues") not in ([], None):
                raise SecurityFixError("groupe non vide avec action none")

    return {"action": action, "group": group, "diagnostics": diagnostics}


def _is_osv_issue(issue):
    labels = issue.get("labels") or []
    if isinstance(labels, dict):
        labels = [labels]
    for label in labels:
        name = label.get("name") if isinstance(label, dict) else label
        if name == "source:osv":
            return True
    body = issue.get("body") or ""
    if not isinstance(body, str):
        return False
    match = RULE_RE.search(body)
    return bool(match and match.group(1).startswith("osv/"))


def osv_packages(issues_doc, plan):
    result = {"packages": [], "diagnostics": [], "osv_only": False}
    if not isinstance(plan, dict) or plan.get("action") != "fix":
        return result
    group = plan.get("group") or {}
    group_issues = group.get("issues") or []
    by_number = {}
    for issue in _issues_list(issues_doc):
        if isinstance(issue, dict) and isinstance(issue.get("number"), int):
            by_number[issue["number"]] = issue

    packages = {}
    diagnostics = []
    osv_numbers = set()
    for number in group_issues:
        issue = by_number.get(number)
        if not issue:
            raise SecurityFixError("issue #%s absente du contexte" % number)
        if not _is_osv_issue(issue):
            continue
        osv_numbers.add(number)
        body = issue.get("body") or ""
        anchors = ANCHOR_RE.findall(body) if isinstance(body, str) else []
        if not anchors:
            diagnostics.append(
                {
                    "issue": number,
                    "reason": "Ancrage OSV introuvable dans l'issue.",
                    "suggestion": "Vérifier l'issue et corriger la dépendance manuellement.",
                }
            )
            continue
        unsupported = False
        added = False
        for anchor in anchors:
            match = ANCHOR_PARTS_RE.match(anchor.strip())
            if (
                not match
                or match.group("path") != CARGO_LOCK
                or not PACKAGE_RE.match(match.group("name"))
                or not match.group("version")
            ):
                unsupported = True
                continue
            package = match.group("name")
            packages.setdefault(package, set()).add(number)
            added = True
        if unsupported or not added:
            diagnostics.append(
                {
                    "issue": number,
                    "reason": "Ancrage OSV hors %s ou invalide (non pris en charge en v1)." % CARGO_LOCK,
                    "suggestion": "Mettre à jour la dépendance et le fichier de verrouillage concernés manuellement.",
                }
            )

    result["packages"] = [
        {"name": name, "issues": sorted(issues)} for name, issues in sorted(packages.items())
    ]
    result["diagnostics"] = sorted(diagnostics, key=lambda item: item["issue"])
    result["osv_only"] = bool(group_issues) and all(number in osv_numbers for number in group_issues)
    return result


def _validate_hash(value):
    if not isinstance(value, str) or not HASH_RE.fullmatch(value):
        raise SecurityFixError("empreinte d'issue invalide")
    return value


def _validate_date(value):
    if not isinstance(value, str) or not DATE_RE.fullmatch(value):
        raise SecurityFixError("date invalide")
    if _parse_day(value) is None:
        raise SecurityFixError("date invalide")
    return value


def render_diagnostic(issue, issue_hash, reason, suggestion):
    issue_hash = _validate_hash(issue_hash)
    reason_text = clean_text(reason, MAX_FIELD) or "non précisé"
    suggestion_text = clean_text(suggestion, MAX_FIELD) or "non précisée"
    return (
        "### Diagnostic automatique — constat non corrigé\n\n"
        "`security-fix` n'a pas tenté de corriger ce constat (issue #%s).\n\n"
        "**Motif** : %s\n\n"
        "**Suggestion** : %s\n\n"
        "<!-- security-fix-diagnostic:%s -->\n"
    ) % (issue, reason_text, suggestion_text, issue_hash)


def render_failure(issue, issue_hash, day):
    issue_hash = _validate_hash(issue_hash)
    day = _validate_date(day)
    return (
        "### Échec de correction automatique\n\n"
        "`security-fix` n'a pas obtenu `nix fmt` et `nix flake check` verts après "
        "3 tours pour l'issue #%s. Aucune PR n'a été ouverte ; nouvelle tentative "
        "après %d jours.\n\n"
        "<!-- security-fix-failed:%s:%s -->\n"
    ) % (issue, MIN_DAYS_BEFORE_RETRY, issue_hash, day)


def render_pr_body(issues_doc, plan):
    validated = validate_plan(plan, issues_doc)
    group = validated["group"]
    if group is None:
        raise SecurityFixError("plan sans groupe à corriger")
    by_number = {}
    for issue in _issues_list(issues_doc):
        if isinstance(issue, dict) and isinstance(issue.get("number"), int):
            by_number[issue["number"]] = issue
    lines = [
        "## Correction automatique `security-fix`",
        "",
        "Groupe lié : sévérité **%s** — %s" % (group["severity"], clean_text(group["reason"], MAX_FIELD)),
        "",
        "### Issues corrigées",
        "",
    ]
    for number in sorted(group["issues"]):
        title = clean_text((by_number.get(number) or {}).get("title") or "", MAX_TITLE)
        lines.append("- Fixes #%s — %s" % (number, title))
    lines.extend(
        [
            "",
            "### Vérifications",
            "",
            "- `nix fmt`",
            "- `nix flake check`",
            "",
            "Relecture humaine requise : aucune fusion automatique.",
            "",
        ]
    )
    return "\n".join(lines)


def _write_json(path, data):
    target = Path(path)
    target.parent.mkdir(parents=True, exist_ok=True)
    target.write_text(json.dumps(data, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")


def _read_json(path):
    try:
        return json.loads(Path(path).read_text(encoding="utf-8"))
    except (OSError, ValueError) as exc:
        raise SecurityFixError("fichier illisible (%s): %s" % (path, exc))


def _write_text(path, text):
    target = Path(path)
    target.parent.mkdir(parents=True, exist_ok=True)
    target.write_text(text, encoding="utf-8")


def _diagnostics_list(source):
    if isinstance(source, list):
        return source
    if isinstance(source, dict) and isinstance(source.get("diagnostics"), list):
        return source["diagnostics"]
    raise SecurityFixError("document de diagnostics invalide")


def cmd_extract(args):
    raw = Path(args.input).read_text(encoding="utf-8")
    _write_json(args.out, extract_plan(raw))


def cmd_validate_plan(args):
    plan = _read_json(args.plan)
    issues = _read_json(args.issues)
    _write_json(args.out, validate_plan(plan, issues))


def cmd_normalize_issues(args):
    raw = _read_json(args.issues)
    comments = {}
    if args.comments_dir:
        directory = Path(args.comments_dir)
        if directory.is_dir():
            for path in sorted(directory.glob("*.json")):
                try:
                    number = int(path.stem)
                except ValueError:
                    continue
                comments[number] = _read_json(path)
    today = _parse_day(args.now) if args.now else date.today()
    if today is None:
        raise SecurityFixError("--now invalide: %s" % args.now)
    _write_json(args.out, {"issues": normalize_issues(raw, comments, today)})


def cmd_osv_packages(args):
    issues = _read_json(args.issues)
    plan = _read_json(args.plan)
    _write_json(args.out, osv_packages(issues, plan))


def _issue_by_number(issues_doc, number):
    for issue in _issues_list(issues_doc):
        if isinstance(issue, dict) and issue.get("number") == number:
            return issue
    raise SecurityFixError("issue #%s absente du contexte" % number)


def cmd_render_diagnostic(args):
    issues = _read_json(args.issues)
    diagnostics = _diagnostics_list(_read_json(args.diagnostics))
    selected = None
    for entry in diagnostics:
        if isinstance(entry, dict) and entry.get("issue") == args.issue:
            selected = entry
            break
    if selected is None:
        raise SecurityFixError("diagnostic absent pour l'issue #%s" % args.issue)
    issue = _issue_by_number(issues, args.issue)
    text = render_diagnostic(
        args.issue,
        issue.get("body_hash"),
        selected.get("reason", ""),
        selected.get("suggestion", ""),
    )
    _write_text(args.out, text)


def cmd_render_failure(args):
    issues = _read_json(args.issues)
    issue = _issue_by_number(issues, args.issue)
    text = render_failure(args.issue, issue.get("body_hash"), args.date)
    _write_text(args.out, text)


def cmd_render_pr_body(args):
    issues = _read_json(args.issues)
    plan = _read_json(args.plan)
    _write_text(args.out, render_pr_body(issues, plan))


def cmd_failure_comment_id(args):
    comments = _read_json(args.comments)
    comment_id = find_failure_comment_id(comments, args.hash)
    if comment_id is not None:
        print(comment_id)


def build_parser():
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="command", required=True)

    p = sub.add_parser("extract")
    p.add_argument("--input", required=True)
    p.add_argument("--out", required=True)
    p.set_defaults(func=cmd_extract)

    p = sub.add_parser("validate-plan")
    p.add_argument("--plan", required=True)
    p.add_argument("--issues", required=True)
    p.add_argument("--out", required=True)
    p.set_defaults(func=cmd_validate_plan)

    p = sub.add_parser("normalize-issues")
    p.add_argument("--issues", required=True)
    p.add_argument("--comments-dir", default=None)
    p.add_argument("--now", default=None)
    p.add_argument("--out", required=True)
    p.set_defaults(func=cmd_normalize_issues)

    p = sub.add_parser("osv-packages")
    p.add_argument("--issues", required=True)
    p.add_argument("--plan", required=True)
    p.add_argument("--out", required=True)
    p.set_defaults(func=cmd_osv_packages)

    p = sub.add_parser("render-diagnostic")
    p.add_argument("--issues", required=True)
    p.add_argument("--diagnostics", required=True)
    p.add_argument("--issue", required=True, type=int)
    p.add_argument("--out", required=True)
    p.set_defaults(func=cmd_render_diagnostic)

    p = sub.add_parser("render-failure")
    p.add_argument("--issues", required=True)
    p.add_argument("--issue", required=True, type=int)
    p.add_argument("--date", required=True)
    p.add_argument("--out", required=True)
    p.set_defaults(func=cmd_render_failure)

    p = sub.add_parser("render-pr-body")
    p.add_argument("--issues", required=True)
    p.add_argument("--plan", required=True)
    p.add_argument("--out", required=True)
    p.set_defaults(func=cmd_render_pr_body)

    p = sub.add_parser("failure-comment-id")
    p.add_argument("--comments", required=True)
    p.add_argument("--hash", required=True)
    p.set_defaults(func=cmd_failure_comment_id)
    return parser


def main(argv=None):
    parser = build_parser()
    args = parser.parse_args(argv)
    try:
        args.func(args)
    except SecurityFixError as exc:
        print("security_fix: %s" % exc, file=sys.stderr)
        return 2
    except OSError as exc:
        print("security_fix: %s" % exc, file=sys.stderr)
        return 2
    return 0


if __name__ == "__main__":
    sys.exit(main())
