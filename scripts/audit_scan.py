#!/usr/bin/env python3
"""Outils déterministes d'audit sécurité, normalisés en constats JSON.

Les rapports bruts peuvent contenir des secrets (gitleaks) : ils restent
dans le répertoire temporaire, sont parsés puis supprimés, et seuls les
constats normalisés/caviardés sortent dans le fichier --out.
"""

import argparse
import json
import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

import audit_findings as af

OSV_LOCKFILES = [
    "modules/features/tools/Cargo.lock",
    "modules/features/dev/kaneo-mcp/package-lock.json",
]

SEVERITY_MAP = {
    "critical": "critical",
    "high": "high",
    "moderate": "medium",
    "medium": "medium",
    "low": "low",
    "error": "high",
    "warning": "medium",
    "note": "low",
}


def _severity(value, default="medium"):
    return SEVERITY_MAP.get(str(value or "").strip().lower(), default)


def parse_gitleaks(report):
    findings = []
    if not isinstance(report, list):
        raise af.AuditError("rapport gitleaks inattendu")
    for item in report:
        if not isinstance(item, dict):
            continue
        rule_id = str(item.get("RuleID") or "unknown")
        path = str(item.get("File") or "unknown")
        line = item.get("StartLine")
        anchor = "%s:%s" % (path, line) if line else path
        findings.append(
            {
                "source": "gitleaks",
                "rule": "gitleaks/%s" % rule_id,
                "category": "secrets",
                "severity": "high",
                "confidence": "high",
                # Pas de chemin ici : gitleaks renvoie parfois un chemin
                # absolu (workspace du runner) avant normalisation.
                "title": "Secret potentiel détecté (%s)" % rule_id,
                "file": path,
                "anchor": anchor,
                "evidence": "Motif `%s` détecté (valeur non recopiée dans le rapport)."
                % rule_id,
                "recommendation": "Retirer le secret du dépôt, le révoquer/rotationner, puis utiliser agenix.",
            }
        )
    return findings


def parse_zizmor(sarif):
    findings = []
    if not isinstance(sarif, dict):
        raise af.AuditError("rapport zizmor inattendu")
    for run in sarif.get("runs", []):
        for result in run.get("results", []):
            rule_id = str(result.get("ruleId") or "unknown")
            message = (result.get("message") or {}).get("text", "").strip()
            location = (result.get("locations") or [{}])[0]
            physical = location.get("physicalLocation") or {}
            uri = (physical.get("artifactLocation") or {}).get("uri", "unknown")
            line = (physical.get("region") or {}).get("startLine")
            anchor = "%s:%s" % (uri, line) if line else uri
            if not message:
                message = "Constat zizmor %s" % rule_id
            findings.append(
                {
                    "source": "zizmor",
                    "rule": rule_id if rule_id.startswith("zizmor/") else "zizmor/%s" % rule_id,
                    "category": "supply-chain",
                    "severity": _severity(result.get("level"), "medium"),
                    "confidence": "high",
                    "title": "Workflow GitHub : %s" % rule_id,
                    "file": uri,
                    "anchor": anchor,
                    "evidence": message,
                    "recommendation": "Corriger le workflow selon la règle zizmor `%s`." % rule_id,
                }
            )
    return findings


def parse_osv(report):
    findings = []
    if not isinstance(report, dict):
        raise af.AuditError("rapport osv inattendu")
    for result in report.get("results", []):
        source_path = (result.get("source") or {}).get("path") or "lockfile"
        for package_entry in result.get("packages", []):
            package = package_entry.get("package") or {}
            name = str(package.get("name") or "unknown")
            version = str(package.get("version") or "unknown")
            for vuln in package_entry.get("vulnerabilities", []):
                advisory = str(vuln.get("id") or "OSV")
                raw_sev = (vuln.get("database_specific") or {}).get("severity")
                if not raw_sev and vuln.get("severity"):
                    raw_sev = "high" if "CVSS" in str(vuln.get("severity")) else "medium"
                summary = str(vuln.get("summary") or vuln.get("details") or "Vulnérabilité connue")
                findings.append(
                    {
                        "source": "osv",
                        "rule": "osv/%s" % advisory,
                        "category": "dependencies",
                        "severity": _severity(raw_sev, "medium"),
                        "confidence": "high",
                        "title": "Vulnérabilité %s dans %s %s" % (advisory, name, version),
                        "file": source_path,
                        "anchor": "%s:%s@%s" % (source_path, name, version),
                        "evidence": summary[:1500],
                        "recommendation": "Mettre à jour `%s` vers une version corrigée (voir l'avis %s)."
                        % (name, advisory),
                    }
                )
    return findings


def normalize_paths(findings, repo_root):
    root = os.path.abspath(repo_root).rstrip("/") + "/"
    normalized = []
    for finding in findings:
        item = dict(finding)
        for field in ("file", "anchor"):
            value = item.get(field, "")
            if isinstance(value, str) and value.startswith(root):
                item[field] = value[len(root) :]
        normalized.append(item)
    return normalized


def _run(cmd, cwd=".", allowed_codes=(0,)):
    proc = subprocess.run(cmd, cwd=cwd, text=True, capture_output=True)
    if proc.returncode not in allowed_codes:
        raise af.AuditError(
            "échec de %s (code %s): %s" % (cmd[0], proc.returncode, proc.stderr.strip()[-500:])
        )
    return proc


def _load_json_report(text, label):
    try:
        return json.loads(text)
    except (TypeError, ValueError) as exc:
        raise af.AuditError("rapport %s invalide: %s" % (label, exc))


def scan(repo_root, tmp_dir, out_path):
    repo_root = str(Path(repo_root).resolve())
    tmp = Path(tmp_dir)
    tmp.mkdir(parents=True, exist_ok=True)
    tools = ["gitleaks", "zizmor", "osv-scanner"]
    missing = [tool for tool in tools if not shutil.which(tool)]
    if missing:
        raise af.AuditError("outils manquants: %s" % ", ".join(missing))

    lists = []

    gitleaks_report = tmp / "gitleaks.json"
    try:
        # --exit-code 0 : le code 1 ne peut être qu'une erreur réelle.
        _run(
            [
                "gitleaks",
                "detect",
                "--source",
                repo_root,
                "--no-git",
                "--redact",
                "--config",
                str(Path(repo_root) / ".gitleaks.toml"),
                "--report-format",
                "json",
                "--report-path",
                str(gitleaks_report),
                "--exit-code",
                "0",
            ],
            cwd=repo_root,
        )
        if not gitleaks_report.exists():
            raise af.AuditError("rapport gitleaks absent")
        report_text = gitleaks_report.read_text(encoding="utf-8")
        data = _load_json_report(report_text, "gitleaks")
        lists.append(parse_gitleaks(data))
    finally:
        if gitleaks_report.exists():
            os.unlink(gitleaks_report)

    zizmor_report = tmp / "zizmor.sarif"
    try:
        workflows = Path(repo_root) / ".github" / "workflows"
        if workflows.is_dir():
            proc = _run(
                [
                    "zizmor",
                    "--format",
                    "sarif",
                    "--no-online-audits",
                    str(workflows),
                ],
                cwd=repo_root,
                allowed_codes=(0, 1),
            )
            if not proc.stdout.strip():
                raise af.AuditError("rapport zizmor absent")
            zizmor_report.write_text(proc.stdout, encoding="utf-8")
            data = _load_json_report(proc.stdout, "zizmor")
            lists.append(parse_zizmor(data))
        else:
            lists.append([])
    finally:
        if zizmor_report.exists():
            os.unlink(zizmor_report)

    osv_report = tmp / "osv.json"
    try:
        cmd = ["osv-scanner", "scan", "source", "--format", "json"]
        for lockfile in OSV_LOCKFILES:
            cmd.extend(["--lockfile", lockfile])
        proc = _run(cmd, cwd=repo_root, allowed_codes=(0, 1))
        if not proc.stdout.strip():
            raise af.AuditError("rapport osv-scanner absent")
        data = _load_json_report(proc.stdout, "osv-scanner")
        lists.append(parse_osv(data))
    finally:
        if osv_report.exists():
            os.unlink(osv_report)

    findings = af.merge_findings(
        [normalize_paths(items, repo_root) for items in lists]
    )
    Path(out_path).write_text(
        json.dumps({"findings": findings}, ensure_ascii=False, indent=2) + "\n",
        encoding="utf-8",
    )
    return findings


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("command", choices=["scan"])
    parser.add_argument("--root", default=".")
    parser.add_argument("--tmp-dir", default=tempfile.gettempdir())
    parser.add_argument("--out", required=True)
    args = parser.parse_args(argv)
    try:
        findings = scan(args.root, args.tmp_dir, args.out)
    except af.AuditError as exc:
        print("audit_scan: %s" % exc, file=sys.stderr)
        return 2
    print("audit_scan: %d constat(s) normalisé(s)" % len(findings))
    return 0


if __name__ == "__main__":
    sys.exit(main())
