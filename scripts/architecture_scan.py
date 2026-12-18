#!/usr/bin/env python3
"""Outils déterministes d'audit architecture : manifeste et scan clippy.

Stdlib uniquement (Python 3.9+). `manifest` produit un inventaire déterministe
des fichiers sources (chemins, lignes, modules Nix) ; `clippy` normalise la
sortie JSON de `cargo clippy` en constats au schéma de `audit_findings.py`
(domaine architecture, source `clippy`). Testé par
scripts/tests/test_architecture_scan.py.
"""

import argparse
import json
import re
import sys
from pathlib import Path

import audit_findings as af

INCLUDE_SUFFIXES = {".nix", ".rs", ".py", ".sh", ".yml", ".yaml", ".nu", ".toml"}
EXCLUDED_DIRS = {".git", ".worktrees", ".agents", ".direnv", "target", "node_modules", "secrets"}
KIND_BY_SUFFIX = {
    ".nix": "nix-module",
    ".rs": "rust",
    ".py": "python",
    ".sh": "shell",
    ".nu": "nu",
    ".yml": "workflow",
    ".yaml": "workflow",
    ".toml": "manifest",
}
MODULE_RE = re.compile(r"flake\.modules\.(nixos|darwin|homeManager|generic)\.([A-Za-z0-9_-]+)")
SEVERITY_BY_LEVEL = {"error": "high", "warning": "medium"}


def _kind(path):
    return KIND_BY_SUFFIX.get(path.suffix, "other")


def _iter_files(root):
    root = Path(root)
    for path in sorted(root.rglob("*")):
        if not path.is_file():
            continue
        rel = path.relative_to(root)
        if any(part in EXCLUDED_DIRS for part in rel.parts):
            continue
        if path.suffix not in INCLUDE_SUFFIXES or path.name.endswith(".lock"):
            continue
        yield path, rel.as_posix()


def build_manifest(root):
    root = Path(root)
    files = []
    modules = set()
    total_lines = 0
    for path, rel in _iter_files(root):
        text = path.read_text(encoding="utf-8", errors="replace")
        lines = len(text.splitlines())
        total_lines += lines
        files.append({"path": rel, "lines": lines, "kind": _kind(path)})
        if path.suffix == ".nix":
            for match in MODULE_RE.finditer(text):
                modules.add((match.group(1), match.group(2), rel))
    module_list = [
        {"class": cls, "name": name, "file": file}
        for cls, name, file in sorted(modules)
    ]
    return {
        "files": files,
        "modules": module_list,
        "counts": {
            "files": len(files),
            "lines": total_lines,
            "modules": len(module_list),
        },
    }


def normalize_path(name, root):
    root_abs = Path(root).resolve()
    path = Path(name)
    if path.is_absolute():
        try:
            return path.resolve().relative_to(root_abs).as_posix()
        except ValueError:
            return path.as_posix()
    rel = path.as_posix()
    if (root_abs / rel).exists():
        return rel
    prefixed = "modules/features/tools/" + rel
    if (root_abs / prefixed).exists():
        return prefixed
    return rel


def _clippy_recommendation(message, code):
    for child in message.get("children") or []:
        if not isinstance(child, dict):
            continue
        if str(child.get("level", "")).lower() == "help" and child.get("message"):
            return str(child["message"]).strip()
    return "Corriger le lint clippy `%s`." % code


def parse_clippy(raw, root="."):
    findings = []
    for line in raw.splitlines():
        line = line.strip()
        if not line.startswith("{"):
            continue
        try:
            item = json.loads(line)
        except ValueError:
            continue
        if not isinstance(item, dict) or item.get("reason") != "compiler-message":
            continue
        message = item.get("message")
        if not isinstance(message, dict):
            continue
        level = str(message.get("level", "")).lower()
        if level not in SEVERITY_BY_LEVEL:
            continue
        raw_code = (message.get("code") or {}).get("code") or "unknown"
        code = str(raw_code)
        rule_code = code[len("clippy::") :] if code.startswith("clippy::") else code
        spans = message.get("spans") or []
        primary = next((s for s in spans if isinstance(s, dict) and s.get("is_primary")), None)
        if primary is None:
            primary = next((s for s in spans if isinstance(s, dict)), {})
        file_name = primary.get("file_name") or ""
        if not file_name:
            continue
        rel = normalize_path(file_name, root)
        text = str(message.get("message") or "").strip()
        rendered = str(message.get("rendered") or text).strip()
        findings.append(
            {
                "source": "clippy",
                "rule": "clippy/%s" % rule_code,
                "category": "conception-rust",
                "severity": SEVERITY_BY_LEVEL[level],
                "confidence": "high",
                "title": "Clippy %s : %s" % (rule_code, text[:120]),
                "file": rel,
                "anchor": rel,
                "evidence": rendered[:1500],
                "recommendation": _clippy_recommendation(message, rule_code),
            }
        )
    return findings


def _write_json(path, data):
    Path(path).write_text(json.dumps(data, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")


def cmd_manifest(args):
    _write_json(args.out, build_manifest(args.root))


def cmd_clippy(args):
    raw = Path(args.input).read_text(encoding="utf-8")
    findings = af.merge_findings([parse_clippy(raw, args.root)], "architecture")
    _write_json(args.out, {"findings": findings})


def build_parser():
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="command", required=True)

    p = sub.add_parser("manifest")
    p.add_argument("--root", default=".")
    p.add_argument("--out", required=True)
    p.set_defaults(func=cmd_manifest)

    p = sub.add_parser("clippy")
    p.add_argument("--input", required=True)
    p.add_argument("--root", default=".")
    p.add_argument("--out", required=True)
    p.set_defaults(func=cmd_clippy)
    return parser


def main(argv=None):
    parser = build_parser()
    args = parser.parse_args(argv)
    try:
        args.func(args)
    except (OSError, ValueError) as exc:
        print("architecture_scan: %s" % exc, file=sys.stderr)
        return 2
    return 0


if __name__ == "__main__":
    sys.exit(main())
