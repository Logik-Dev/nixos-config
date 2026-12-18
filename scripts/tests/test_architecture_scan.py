import json
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

import architecture_scan as scan
import audit_findings as af


class ManifestTests(unittest.TestCase):
    def test_build_manifest_is_sorted_and_extracts_modules(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "modules" / "features").mkdir(parents=True)
            (root / "modules" / "features" / "foo.nix").write_text(
                "{\n  flake.modules.nixos.foo = {\n    x = 1;\n  };\n}\n",
                encoding="utf-8",
            )
            (root / "scripts").mkdir()
            (root / "scripts" / "tool.py").write_text("print(1)\n", encoding="utf-8")
            (root / "target").mkdir()
            (root / "target" / "ignored.rs").write_text("fn x() {}\n", encoding="utf-8")
            manifest = scan.build_manifest(root)
        paths = [item["path"] for item in manifest["files"]]
        self.assertEqual(paths, ["modules/features/foo.nix", "scripts/tool.py"])
        self.assertEqual(manifest["counts"], {"files": 2, "lines": 6, "modules": 1})
        self.assertEqual(
            manifest["modules"],
            [{"class": "nixos", "name": "foo", "file": "modules/features/foo.nix"}],
        )
        self.assertEqual(manifest["files"][0]["kind"], "nix-module")
        self.assertEqual(manifest["files"][1]["kind"], "python")

    def test_build_manifest_is_deterministic(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "b.sh").write_text("echo b\n", encoding="utf-8")
            (root / "a.sh").write_text("echo a\n", encoding="utf-8")
            first = scan.build_manifest(root)
            second = scan.build_manifest(root)
        self.assertEqual(first, second)
        self.assertEqual([f["path"] for f in first["files"]], ["a.sh", "b.sh"])


def clippy_line(level="warning", code="clippy::needless_return", file_name="homelab-tools/src/main.rs"):
    return json.dumps(
        {
            "reason": "compiler-message",
            "message": {
                "level": level,
                "message": "unnecessary `return`",
                "code": {"code": code},
                "rendered": "warning: unnecessary `return`\n",
                "spans": [
                    {
                        "file_name": file_name,
                        "line_start": 12,
                        "column_start": 5,
                        "is_primary": True,
                    }
                ],
                "children": [
                    {"level": "help", "message": "remove this `return`"},
                ],
            },
        }
    )


class ClippyTests(unittest.TestCase):
    def test_parses_warning_into_architecture_finding(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            target = root / "modules" / "features" / "tools" / "homelab-tools" / "src" / "main.rs"
            target.parent.mkdir(parents=True)
            target.write_text("fn main() {}\n", encoding="utf-8")
            raw = "\n".join(
                [
                    "non json line",
                    clippy_line(),
                    json.dumps({"reason": "build-finished", "success": True}),
                ]
            )
            findings = scan.parse_clippy(raw, root)
        self.assertEqual(len(findings), 1)
        finding = af.validate_finding(findings[0], "architecture")
        self.assertEqual(finding["source"], "clippy")
        self.assertEqual(finding["category"], "conception-rust")
        self.assertEqual(finding["rule"], "clippy/needless_return")
        self.assertEqual(finding["severity"], "medium")
        self.assertEqual(finding["file"], "modules/features/tools/homelab-tools/src/main.rs")
        self.assertEqual(finding["anchor"], finding["file"])
        self.assertNotIn(":12", finding["anchor"])
        self.assertEqual(finding["recommendation"], "remove this `return`")

    def test_maps_error_and_dedups_same_rule_and_anchor(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            target = root / "modules" / "features" / "tools" / "lab-restore" / "src" / "lib.rs"
            target.parent.mkdir(parents=True)
            target.write_text("fn x() {}\n", encoding="utf-8")
            raw = "\n".join(
                [
                    clippy_line(level="warning", code="dead_code", file_name="lab-restore/src/lib.rs"),
                    clippy_line(level="error", code="dead_code", file_name="lab-restore/src/lib.rs"),
                ]
            )
            findings = af.merge_findings([scan.parse_clippy(raw, root)], "architecture")
        self.assertEqual(len(findings), 1)
        self.assertEqual(findings[0]["severity"], "high")
        self.assertEqual(findings[0]["rule"], "clippy/dead_code")

    def test_ignores_messages_without_file(self):
        line = json.dumps(
            {
                "reason": "compiler-message",
                "message": {"level": "warning", "message": "x", "code": None, "spans": []},
            }
        )
        self.assertEqual(scan.parse_clippy(line, "."), [])


if __name__ == "__main__":
    unittest.main()
