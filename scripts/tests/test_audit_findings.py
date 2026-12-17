import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

import audit_findings as af


def finding(**overrides):
    base = {
        "source": "agent",
        "rule": "agent/exposure-unauthed-route",
        "category": "exposure",
        "severity": "high",
        "confidence": "high",
        "title": "Route Traefik exposée sans Authelia",
        "file": "modules/features/networking/traefik/dynamic.nix",
        "anchor": "modules/features/networking/traefik/dynamic.nix#traefik.services.foo.enableAuthelia",
        "evidence": "La route est déclarée avec enableAuthelia = false.",
        "recommendation": "Activer Authelia ou documenter l'exception.",
    }
    base.update(overrides)
    return base


class ExtractTests(unittest.TestCase):
    def test_extracts_fenced_json_block_from_prose(self):
        raw = """Analyse terminée.
```json
{"findings": [{"source": "agent", "rule": "r", "category": "auth", "severity": "high", "confidence": "high", "title": "T", "file": "a.nix", "anchor": "a.nix#x", "evidence": "e", "recommendation": "r"}]}
```
Merci.
"""
        doc = af.extract_agent_findings(raw)
        self.assertEqual(len(doc["findings"]), 1)
        self.assertEqual(doc["findings"][0]["rule"], "r")

    def test_fails_on_missing_json(self):
        with self.assertRaises(af.AuditError):
            af.extract_agent_findings("aucun json ici")

    def test_fails_on_invalid_json(self):
        with self.assertRaises(af.AuditError):
            af.extract_agent_findings("```json\n{bad}\n```")


class ValidateAndMergeTests(unittest.TestCase):
    def test_rejects_low_confidence(self):
        with self.assertRaises(af.AuditError):
            af.validate_finding(finding(confidence="low"))

    def test_rejects_unknown_source(self):
        with self.assertRaises(af.AuditError):
            af.validate_finding(finding(source="nuclei"))

    def test_key_is_stable_and_ignores_line_number(self):
        a = af.validate_finding(finding(anchor="modules/features/tools/foo.py:12"))
        b = af.validate_finding(finding(anchor="modules/features/tools/foo.py:42"))
        self.assertEqual(af.finding_key(a), af.finding_key(b))

    def test_dedup_keeps_highest_severity(self):
        low = finding(severity="low")
        high = finding(severity="high", title="Titre plus grave")
        merged = af.merge_findings([[low], [high]])
        self.assertEqual(len(merged), 1)
        self.assertEqual(merged[0]["severity"], "high")
        self.assertEqual(merged[0]["title"], "Titre plus grave")


class PlanTests(unittest.TestCase):
    def issues(self, *entries):
        return list(entries)

    def test_creates_issue_when_absent(self):
        f = af.validate_finding(finding())
        plan = af.plan_actions({"findings": [f]}, [])
        self.assertEqual(plan[0]["action"], "create")

    def test_skips_when_issue_open(self):
        f = af.validate_finding(finding())
        key = af.finding_key(f)
        issue = {
            "number": 12,
            "state": "open",
            "state_reason": None,
            "body": f"texte\n<!-- audit-key:{key} -->\n",
        }
        plan = af.plan_actions({"findings": [f]}, [issue])
        self.assertEqual(plan[0]["action"], "skip")
        self.assertEqual(plan[0]["issue_number"], 12)

    def test_reopens_closed_completed(self):
        f = af.validate_finding(finding())
        key = af.finding_key(f)
        issue = {
            "number": 13,
            "state": "closed",
            "state_reason": "completed",
            "body": f"<!-- audit-key:{key} -->",
        }
        plan = af.plan_actions({"findings": [f]}, [issue])
        self.assertEqual(plan[0]["action"], "reopen")

    def test_skips_closed_not_planned(self):
        f = af.validate_finding(finding())
        key = af.finding_key(f)
        issue = {
            "number": 14,
            "state": "closed",
            "state_reason": "not_planned",
            "body": f"<!-- audit-key:{key} -->",
        }
        plan = af.plan_actions({"findings": [f]}, [issue])
        self.assertEqual(plan[0]["action"], "skip_not_planned")

    def test_summarize_issues_extracts_rule_and_anchor(self):
        key = "0123456789abcdef"
        issue = {
            "number": 42,
            "title": "Un titre",
            "state": "open",
            "body": (
                f"<!-- audit-key:{key} -->\n"
                "- **Règle** : `agent/exposure`\n"
                "- **Ancrage** : `modules/x.nix#option`\n"
            ),
        }
        summary = af.summarize_issues([issue])
        self.assertEqual(
            summary,
            [
                {
                    "number": 42,
                    "title": "Un titre",
                    "rule": "agent/exposure",
                    "anchor": "modules/x.nix#option",
                }
            ],
        )

    def test_summarize_issues_excludes_closed_issues(self):
        body = (
            "<!-- audit-key:0123456789abcdef -->\n"
            "- **Règle** : `agent/exposure`\n"
            "- **Ancrage** : `modules/x.nix#option`\n"
        )
        issues = [
            {"number": 1, "title": "Ouverte", "state": "open", "body": body},
            {"number": 2, "title": "Fermée", "state": "closed", "body": body},
        ]
        summary = af.summarize_issues(issues)
        self.assertEqual([item["number"] for item in summary], [1])

    def test_render_issue_contains_marker_and_no_secret(self):
        f = af.validate_finding(finding())
        body = af.render_issue(f, "abc123")
        self.assertIn(f"<!-- audit-key:{af.finding_key(f)} -->", body)
        self.assertIn("modules/features/networking/traefik/dynamic.nix#traefik.services.foo.enableAuthelia", body)
        self.assertNotIn("ghp_", body)


if __name__ == "__main__":
    unittest.main()
