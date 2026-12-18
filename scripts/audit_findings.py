#!/usr/bin/env python3
"""Validation, empreinte et publication des constats d'audit (sécurité, architecture).

Stdlib uniquement (Python 3.9+). Le domaine (`--domain security|architecture`)
paramètre sources, catégories, label, titre et marqueur de dédup. Les
sous-commandes pures (extract, merge, plan, summarize-issues) sont testées par
scripts/tests/test_audit_findings.py. `apply` appelle `gh` avec le jeton passé
par GH_TOKEN (jamais en argument).
"""

import argparse
import hashlib
import json
import os
import re
import subprocess
import sys
import tempfile
from pathlib import Path

ALLOWED_SEVERITIES = {"critical", "high", "medium", "low"}
ALLOWED_CONFIDENCES = {"high", "medium"}
SEVERITY_RANK = {"low": 1, "medium": 2, "high": 3, "critical": 4}
CONFIDENCE_RANK = {"medium": 1, "high": 2}

RULE_RE = re.compile(r"^\s*-\s*\*\*Règle\*\*\s*:\s*`([^`]+)`\s*$", re.MULTILINE)
ANCHOR_RE = re.compile(r"^\s*-\s*\*\*Ancrage\*\*\s*:\s*`([^`]+)`\s*$", re.MULTILINE)
FENCE_RE = re.compile(r"```(?:json)?\s*\n(.*?)```", re.DOTALL | re.IGNORECASE)

# Un domaine d'audit paramètre sources, catégories, label, préfixe de titre et
# marqueur de dédup. Les marqueurs sont distincts pour que le publieur d'un
# domaine ne relise jamais les issues de l'autre.
DOMAINS = {
    "security": {
        "sources": {"gitleaks", "zizmor", "osv", "agent"},
        "categories": {
            "secrets",
            "exposure",
            "auth",
            "privileges",
            "hardening",
            "supply-chain",
            "containers",
            "dependencies",
            "crypto",
            "audit-logging",
        },
        "label": "security",
        "title_prefix": "[audit]",
        "marker": "audit-key",
        "marker_re": re.compile(r"<!--\s*audit-key:([0-9a-f]{16})\s*-->"),
    },
    "architecture": {
        "sources": {"clippy", "agent"},
        "categories": {
            "structure-modulaire",
            "duplication",
            "couplage",
            "conception-rust",
            "scripts",
            "conception-options",
        },
        "label": "architecture",
        "title_prefix": "[architecture]",
        "marker": "architecture-audit-key",
        "marker_re": re.compile(r"<!--\s*architecture-audit-key:([0-9a-f]{16})\s*-->"),
    },
}

LABEL_COLORS = {
    "audit": "5319e7",
    "security": "d93f0b",
    "architecture": "0052cc",
    "severity:critical": "b60205",
    "severity:high": "d93f0b",
    "severity:medium": "fbca04",
    "severity:low": "0e8a16",
    "source:gitleaks": "1d76db",
    "source:zizmor": "1d76db",
    "source:osv": "1d76db",
    "source:clippy": "1d76db",
    "source:agent": "1d76db",
}


class AuditError(Exception):
    pass


def _domain(domain):
    if domain not in DOMAINS:
        raise AuditError("domaine inconnu: %s" % domain)
    return DOMAINS[domain]


def _require_str(obj, name, allow_empty=False):
    value = obj.get(name)
    if not isinstance(value, str):
        raise AuditError("champ %s manquant ou non textuel" % name)
    value = value.strip()
    if not allow_empty and not value:
        raise AuditError("champ %s vide" % name)
    return value


def validate_finding(raw, domain="security"):
    cfg = _domain(domain)
    if not isinstance(raw, dict):
        raise AuditError("constat non objet")
    finding = {
        "source": _require_str(raw, "source"),
        "rule": _require_str(raw, "rule"),
        "category": _require_str(raw, "category"),
        "severity": _require_str(raw, "severity").lower(),
        "confidence": _require_str(raw, "confidence").lower(),
        "title": _require_str(raw, "title"),
        "file": _require_str(raw, "file"),
        "anchor": _require_str(raw, "anchor"),
        "evidence": _require_str(raw, "evidence"),
        "recommendation": _require_str(raw, "recommendation"),
    }
    if finding["source"] not in cfg["sources"]:
        raise AuditError("source inconnue: %s" % finding["source"])
    if finding["category"] not in cfg["categories"]:
        raise AuditError("catégorie inconnue: %s" % finding["category"])
    if finding["severity"] not in ALLOWED_SEVERITIES:
        raise AuditError("sévérité inconnue: %s" % finding["severity"])
    if finding["confidence"] not in ALLOWED_CONFIDENCES:
        raise AuditError("confiance refusée: %s" % finding["confidence"])
    if finding["file"].startswith("/") or ".." in Path(finding["file"]).parts:
        raise AuditError("chemin de fichier invalide: %s" % finding["file"])
    return finding


def finding_key(finding):
    anchor = re.sub(r":\d+(?::\d+)?$", "", finding["anchor"])
    payload = "%s\n%s" % (finding["rule"], anchor)
    return hashlib.sha256(payload.encode("utf-8")).hexdigest()[:16]


def parse_findings_doc(doc, domain="security"):
    if isinstance(doc, list):
        items = doc
    elif isinstance(doc, dict) and isinstance(doc.get("findings"), list):
        items = doc["findings"]
    else:
        raise AuditError("document de constats invalide (attendu {findings: [...]})")
    return [validate_finding(item, domain) for item in items]


def extract_agent_findings(raw, domain="security"):
    text = raw.strip()
    candidates = []
    if text:
        candidates.append(text)
    for match in FENCE_RE.finditer(raw):
        candidates.append(match.group(1).strip())
    # On privilégie le dernier bloc JSON valide (la synthèse finale de l'agent),
    # puis le texte complet s'il est lui-même du JSON.
    for candidate in reversed(candidates):
        try:
            doc = json.loads(candidate)
        except (ValueError, TypeError):
            continue
        try:
            return {"findings": parse_findings_doc(doc, domain)}
        except AuditError:
            continue
    raise AuditError("aucun bloc JSON de constats valide trouvé")


def merge_findings(finding_lists, domain="security"):
    best = {}
    for items in finding_lists:
        for raw in items:
            finding = validate_finding(raw, domain)
            key = finding_key(finding)
            current = best.get(key)
            if current is None:
                best[key] = finding
                continue
            new_rank = (
                SEVERITY_RANK[finding["severity"]],
                CONFIDENCE_RANK[finding["confidence"]],
            )
            old_rank = (
                SEVERITY_RANK[current["severity"]],
                CONFIDENCE_RANK[current["confidence"]],
            )
            if new_rank > old_rank:
                best[key] = finding
    return list(best.values())


def cap_findings(findings_doc, max_findings, domain="security"):
    findings = parse_findings_doc(findings_doc, domain)
    ranked = sorted(
        enumerate(findings),
        key=lambda pair: (
            -SEVERITY_RANK[pair[1]["severity"]],
            -CONFIDENCE_RANK[pair[1]["confidence"]],
            pair[0],
        ),
    )
    kept = [finding for _, finding in ranked[:max_findings]]
    deferred = max(0, len(ranked) - max_findings)
    return {"findings": kept}, deferred


def extract_key(body, domain="security"):
    if not isinstance(body, str):
        return None
    match = _domain(domain)["marker_re"].search(body)
    return match.group(1) if match else None


def _flatten_issues(data):
    if isinstance(data, dict) and isinstance(data.get("issues"), list):
        data = data["issues"]
    if not isinstance(data, list):
        raise AuditError("liste d'issues invalide")
    issues = []
    for item in data:
        if isinstance(item, list):
            issues.extend(_flatten_issues(item))
        elif isinstance(item, dict):
            if "pull_request" in item and "number" not in item:
                continue
            issues.append(item)
    return issues


def load_issues(path):
    try:
        data = json.loads(Path(path).read_text(encoding="utf-8"))
    except (OSError, ValueError) as exc:
        raise AuditError("issues illisibles: %s" % exc)
    return _flatten_issues(data)


def plan_actions(findings_doc, issues, domain="security"):
    findings = parse_findings_doc(findings_doc, domain)
    by_key = {}
    for issue in issues:
        if issue.get("pull_request"):
            continue
        key = extract_key(issue.get("body", ""), domain)
        if not key:
            continue
        current = by_key.get(key)
        if current is None:
            by_key[key] = issue
        elif str(current.get("state", "")).lower() != "open" and str(issue.get("state", "")).lower() == "open":
            by_key[key] = issue

    actions = []
    seen = set()
    for finding in findings:
        key = finding_key(finding)
        if key in seen:
            continue
        seen.add(key)
        issue = by_key.get(key)
        if issue is None:
            actions.append({"action": "create", "key": key, "finding": finding})
            continue
        state = str(issue.get("state", "")).lower()
        reason = issue.get("state_reason", issue.get("stateReason"))
        reason = str(reason or "").lower()
        if state == "open":
            actions.append(
                {
                    "action": "skip",
                    "key": key,
                    "issue_number": issue.get("number"),
                    "finding": finding,
                }
            )
        elif reason == "completed":
            actions.append(
                {
                    "action": "reopen",
                    "key": key,
                    "issue_number": issue.get("number"),
                    "finding": finding,
                }
            )
        else:
            actions.append(
                {
                    "action": "skip_not_planned",
                    "key": key,
                    "issue_number": issue.get("number"),
                    "finding": finding,
                }
            )
    return actions


def summarize_issues(issues, domain="security"):
    summary = []
    for issue in issues:
        if issue.get("pull_request"):
            continue
        if str(issue.get("state", "")).lower() != "open":
            continue
        body = issue.get("body", "") or ""
        if not extract_key(body, domain):
            continue
        rule = RULE_RE.search(body)
        anchor = ANCHOR_RE.search(body)
        if not rule or not anchor:
            continue
        summary.append(
            {
                "number": issue.get("number"),
                "title": issue.get("title", ""),
                "rule": rule.group(1),
                "anchor": anchor.group(1),
            }
        )
    return summary


def issue_labels(finding, domain="security"):
    cfg = _domain(domain)
    return [
        "audit",
        cfg["label"],
        "severity:%s" % finding["severity"],
        "source:%s" % finding["source"],
    ]


def issue_title(finding, domain="security"):
    cfg = _domain(domain)
    return "%s[%s] %s" % (cfg["title_prefix"], finding["severity"], finding["title"])


def render_issue(finding, commit, domain="security"):
    cfg = _domain(domain)
    key = finding_key(finding)
    return (
        "<!-- %s:%s -->\n"
        "- **Règle** : `%s`\n"
        "- **Ancrage** : `%s`\n"
        "- **Sévérité** : %s\n"
        "- **Confiance** : %s\n"
        "- **Source** : %s\n"
        "- **Commit** : `%s`\n\n"
        "### Preuve\n\n%s\n\n"
        "### Remédiation\n\n%s\n"
    ) % (
        cfg["marker"],
        key,
        finding["rule"],
        finding["anchor"],
        finding["severity"],
        finding["confidence"],
        finding["source"],
        commit,
        finding["evidence"],
        finding["recommendation"],
    )


def _write_json(path, data):
    Path(path).write_text(json.dumps(data, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")


def _run_gh(args, token, input_text=None):
    env = dict(os.environ)
    env["GH_TOKEN"] = token
    proc = subprocess.run(
        ["gh"] + args,
        input=input_text,
        text=True,
        capture_output=True,
        env=env,
    )
    if proc.returncode != 0:
        raise AuditError("gh %s a échoué: %s" % (" ".join(args[:3]), proc.stderr.strip()))
    return proc.stdout.strip()


def apply_plan(actions, token_file, repo, commit, dry_run=False, domain="security"):
    results = []
    if dry_run:
        for item in actions:
            results.append(
                {
                    "action": item["action"],
                    "key": item["key"],
                    "issue_number": item.get("issue_number"),
                    "title": issue_title(item["finding"], domain),
                }
            )
        return results

    token = Path(token_file).read_text(encoding="utf-8").strip()
    if not token:
        raise AuditError("jeton vide: %s" % token_file)

    labels_ready = set()
    for item in actions:
        action = item["action"]
        if action.startswith("skip"):
            results.append({"action": action, "key": item["key"], "issue_number": item.get("issue_number")})
            continue
        finding = item["finding"]
        labels = issue_labels(finding, domain)
        if action == "create":
            for label in labels:
                if label in labels_ready:
                    continue
                color = LABEL_COLORS.get(label, "ededed")
                _run_gh(
                    ["label", "create", label, "--repo", repo, "--color", color, "--force"],
                    token,
                )
                labels_ready.add(label)
            with tempfile.NamedTemporaryFile("w", encoding="utf-8", delete=False) as tmp:
                tmp.write(render_issue(finding, commit, domain))
                body_path = tmp.name
            try:
                label_args = []
                for label in labels:
                    label_args.extend(["--label", label])
                url = _run_gh(
                    [
                        "issue",
                        "create",
                        "--repo",
                        repo,
                        "--title",
                        issue_title(finding, domain),
                        "--body-file",
                        body_path,
                    ]
                    + label_args,
                    token,
                )
            finally:
                os.unlink(body_path)
            results.append({"action": "create", "key": item["key"], "url": url})
        elif action == "reopen":
            number = str(item["issue_number"])
            _run_gh(
                [
                    "issue",
                    "comment",
                    number,
                    "--repo",
                    repo,
                    "--body",
                    "Toujours présent au commit `%s` (empreinte `%s`)." % (commit, item["key"]),
                ],
                token,
            )
            _run_gh(["issue", "reopen", number, "--repo", repo], token)
            results.append({"action": "reopen", "key": item["key"], "issue_number": item["issue_number"]})
    return results


def cmd_extract(args):
    raw = Path(args.input).read_text(encoding="utf-8")
    doc = extract_agent_findings(raw, args.domain)
    _write_json(args.output, doc)


def cmd_merge(args):
    lists = []
    for path in args.input:
        data = json.loads(Path(path).read_text(encoding="utf-8"))
        lists.append(parse_findings_doc(data, args.domain))
    _write_json(args.output, {"findings": merge_findings(lists, args.domain)})


def cmd_plan(args):
    findings_doc = json.loads(Path(args.findings).read_text(encoding="utf-8"))
    issues = load_issues(args.issues)
    actions = plan_actions(findings_doc, issues, args.domain)
    _write_json(args.out, {"actions": actions})


def cmd_cap(args):
    findings_doc = json.loads(Path(args.input).read_text(encoding="utf-8"))
    capped, deferred = cap_findings(findings_doc, args.max, args.domain)
    _write_json(args.output, capped)
    if deferred:
        print("audit_findings: %d constat(s) reporté(s) (plafond %d)" % (deferred, args.max), file=sys.stderr)


def cmd_summarize(args):
    issues = load_issues(args.input)
    _write_json(args.out, summarize_issues(issues, args.domain))


def cmd_apply(args):
    plan_doc = json.loads(Path(args.plan).read_text(encoding="utf-8"))
    actions = plan_doc.get("actions", plan_doc) if isinstance(plan_doc, dict) else plan_doc
    results = apply_plan(
        actions, args.token_file, args.repo, args.commit, dry_run=args.dry_run, domain=args.domain
    )
    _write_json(args.out, results)


def _add_domain(p):
    p.add_argument("--domain", choices=sorted(DOMAINS), default="security")


def build_parser():
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="command", required=True)

    p = sub.add_parser("extract")
    _add_domain(p)
    p.add_argument("--input", required=True)
    p.add_argument("--output", required=True)
    p.set_defaults(func=cmd_extract)

    p = sub.add_parser("merge")
    _add_domain(p)
    p.add_argument("--input", action="append", required=True)
    p.add_argument("--output", required=True)
    p.set_defaults(func=cmd_merge)

    p = sub.add_parser("plan")
    _add_domain(p)
    p.add_argument("--findings", required=True)
    p.add_argument("--issues", required=True)
    p.add_argument("--out", required=True)
    p.set_defaults(func=cmd_plan)

    p = sub.add_parser("cap")
    _add_domain(p)
    p.add_argument("--input", required=True)
    p.add_argument("--output", required=True)
    p.add_argument("--max", type=int, default=10)
    p.set_defaults(func=cmd_cap)

    p = sub.add_parser("summarize-issues")
    _add_domain(p)
    p.add_argument("--input", required=True)
    p.add_argument("--out", required=True)
    p.set_defaults(func=cmd_summarize)

    p = sub.add_parser("apply")
    _add_domain(p)
    p.add_argument("--plan", required=True)
    p.add_argument("--token-file", required=True)
    p.add_argument("--repo", required=True)
    p.add_argument("--commit", default="unknown")
    p.add_argument("--dry-run", action="store_true")
    p.add_argument("--out", required=True)
    p.set_defaults(func=cmd_apply)
    return parser


def main(argv=None):
    parser = build_parser()
    args = parser.parse_args(argv)
    try:
        args.func(args)
    except AuditError as exc:
        print("audit_findings: %s" % exc, file=sys.stderr)
        return 2
    return 0


if __name__ == "__main__":
    sys.exit(main())
