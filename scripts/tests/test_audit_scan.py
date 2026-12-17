import json
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

import audit_scan as scan


class GitleaksTests(unittest.TestCase):
    def test_parses_and_never_leaks_secret_value(self):
        report = [
            {
                "RuleID": "generic-api-key",
                "Description": "Generic API Key",
                "File": "modules/foo.nix",
                "StartLine": 12,
                "Secret": "FAKE_SECRET_SHOULD_NOT_APPEAR",
                "Match": "api_key = \"FAKE_SECRET_SHOULD_NOT_APPEAR\"",
                "Commit": "",
            }
        ]
        findings = scan.parse_gitleaks(report)
        text = json.dumps(findings)
        self.assertEqual(len(findings), 1)
        self.assertNotIn("FAKE_SECRET_SHOULD_NOT_APPEAR", text)
        self.assertEqual(findings[0]["source"], "gitleaks")
        self.assertEqual(findings[0]["category"], "secrets")
        self.assertEqual(findings[0]["file"], "modules/foo.nix")
        self.assertNotIn("modules/foo.nix", findings[0]["title"])
        self.assertEqual(
            findings[0]["title"], "Secret potentiel détecté (generic-api-key)"
        )


class ZizmorTests(unittest.TestCase):
    def test_parses_sarif_results(self):
        sarif = {
            "runs": [
                {
                    "results": [
                        {
                            "ruleId": "unpinned-uses",
                            "level": "error",
                            "message": {"text": "Action non épinglée"},
                            "locations": [
                                {
                                    "physicalLocation": {
                                        "artifactLocation": {"uri": ".github/workflows/ci.yml"},
                                        "region": {"startLine": 42},
                                    }
                                }
                            ],
                        }
                    ]
                }
            ]
        }
        findings = scan.parse_zizmor(sarif)
        self.assertEqual(len(findings), 1)
        self.assertEqual(findings[0]["source"], "zizmor")
        self.assertEqual(findings[0]["rule"], "zizmor/unpinned-uses")
        self.assertEqual(findings[0]["severity"], "high")
        self.assertEqual(findings[0]["file"], ".github/workflows/ci.yml")


class OsvTests(unittest.TestCase):
    def test_parses_lockfile_vulnerabilities(self):
        report = {
            "results": [
                {
                    "source": {"path": "modules/features/tools/Cargo.lock"},
                    "packages": [
                        {
                            "package": {"name": "crate-a", "version": "1.0.0"},
                            "vulnerabilities": [
                                {
                                    "id": "RUSTSEC-2026-0001",
                                    "summary": "Faille de test",
                                    "database_specific": {"severity": "HIGH"},
                                }
                            ],
                        }
                    ],
                }
            ]
        }
        findings = scan.parse_osv(report)
        self.assertEqual(len(findings), 1)
        self.assertEqual(findings[0]["source"], "osv")
        self.assertEqual(findings[0]["severity"], "high")
        self.assertIn("crate-a@1.0.0", findings[0]["anchor"])
        self.assertEqual(findings[0]["file"], "modules/features/tools/Cargo.lock")


if __name__ == "__main__":
    unittest.main()
