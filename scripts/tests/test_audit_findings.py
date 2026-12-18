import json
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


def architecture_finding(**overrides):
    base = {
        "source": "agent",
        "rule": "arch/duplication-copy",
        "category": "duplication",
        "severity": "medium",
        "confidence": "high",
        "title": "Duplication entre deux modules",
        "file": "modules/features/example.nix",
        "anchor": "modules/features/example.nix#flake.modules.nixos.example",
        "evidence": "Deux modules répètent la même configuration.",
        "recommendation": "Extraire une option ou un helper partagé.",
    }
    base.update(overrides)
    return base


class ArchitectureDomainTests(unittest.TestCase):
    def test_validates_architecture_source_and_category(self):
        f = af.validate_finding(architecture_finding(), "architecture")
        self.assertEqual(f["category"], "duplication")
        f_clippy = af.validate_finding(
            architecture_finding(source="clippy", category="conception-rust"), "architecture"
        )
        self.assertEqual(f_clippy["source"], "clippy")

    def test_rejects_security_category_and_source_for_architecture(self):
        with self.assertRaises(af.AuditError):
            af.validate_finding(architecture_finding(category="secrets"), "architecture")
        with self.assertRaises(af.AuditError):
            af.validate_finding(architecture_finding(source="gitleaks"), "architecture")

    def test_rejects_architecture_category_for_security(self):
        with self.assertRaises(af.AuditError):
            af.validate_finding(architecture_finding(), "security")

    def test_extracts_architecture_agent_findings(self):
        raw = (
            "```json\n"
            + json.dumps({"findings": [architecture_finding()]})
            + "\n```"
        )
        doc = af.extract_agent_findings(raw, "architecture")
        self.assertEqual(len(doc["findings"]), 1)
        self.assertEqual(doc["findings"][0]["rule"], "arch/duplication-copy")

    def test_architecture_marker_labels_and_title_are_distinct(self):
        f = af.validate_finding(architecture_finding(), "architecture")
        body = af.render_issue(f, "abc123", "architecture")
        key = af.finding_key(f)
        self.assertIn("<!-- architecture-audit-key:%s -->" % key, body)
        self.assertNotIn("<!-- audit-key:", body)
        labels = af.issue_labels(f, "architecture")
        self.assertEqual(labels, ["audit", "architecture", "severity:medium", "source:agent"])
        self.assertEqual(af.issue_title(f, "architecture"), "[architecture][medium] Duplication entre deux modules")

    def test_security_output_is_unchanged(self):
        f = af.validate_finding(finding(), "security")
        body = af.render_issue(f, "abc123")
        self.assertIn("<!-- audit-key:%s -->" % af.finding_key(f), body)
        self.assertEqual(af.issue_labels(f), ["audit", "security", "severity:high", "source:agent"])
        self.assertEqual(af.issue_title(f), "[audit][high] Route Traefik exposée sans Authelia")

    def test_markers_do_not_cross_match(self):
        sec = af.render_issue(af.validate_finding(finding()), "c", "security")
        arch = af.render_issue(af.validate_finding(architecture_finding(), "architecture"), "c", "architecture")
        self.assertIsNotNone(af.extract_key(sec, "security"))
        self.assertIsNone(af.extract_key(sec, "architecture"))
        self.assertIsNotNone(af.extract_key(arch, "architecture"))
        self.assertIsNone(af.extract_key(arch, "security"))

    def test_plan_ignores_security_issue_with_same_key(self):
        f = af.validate_finding(architecture_finding(), "architecture")
        key = af.finding_key(f)
        security_issue = {
            "number": 20,
            "state": "open",
            "state_reason": None,
            "body": f"<!-- audit-key:{key} -->",
        }
        plan = af.plan_actions({"findings": [f]}, [security_issue], "architecture")
        self.assertEqual(plan[0]["action"], "create")

        architecture_issue = {
            "number": 21,
            "state": "closed",
            "state_reason": "completed",
            "body": f"<!-- architecture-audit-key:{key} -->",
        }
        plan = af.plan_actions({"findings": [f]}, [architecture_issue], "architecture")
        self.assertEqual(plan[0]["action"], "reopen")
        self.assertEqual(plan[0]["issue_number"], 21)

    def test_summarize_issues_filters_by_domain_marker(self):
        security_body = (
            "<!-- audit-key:0123456789abcdef -->\n"
            "- **Règle** : `agent/exposure`\n"
            "- **Ancrage** : `modules/x.nix#option`\n"
        )
        architecture_body = (
            "<!-- architecture-audit-key:fedcba9876543210 -->\n"
            "- **Règle** : `arch/duplication-copy`\n"
            "- **Ancrage** : `modules/y.nix#flake.modules.nixos.y`\n"
        )
        issues = [
            {"number": 1, "title": "Sécurité", "state": "open", "body": security_body},
            {"number": 2, "title": "Architecture", "state": "open", "body": architecture_body},
        ]
        self.assertEqual([item["number"] for item in af.summarize_issues(issues)], [1])
        self.assertEqual(
            [item["number"] for item in af.summarize_issues(issues, "architecture")], [2]
        )

    def test_cap_actions_ignores_existing_issues_and_keeps_top_actionable(self):
        existing = af.validate_finding(
            architecture_finding(rule="arch/r-open", severity="critical"), "architecture"
        )
        key = af.finding_key(existing)
        open_issue = {
            "number": 30,
            "state": "open",
            "state_reason": None,
            "body": f"<!-- architecture-audit-key:{key} -->",
        }
        findings = [
            existing,
            architecture_finding(rule="arch/r-low", severity="low", title="bas"),
            architecture_finding(rule="arch/r-critical", severity="critical", title="critique"),
            architecture_finding(rule="arch/r-medium", severity="medium", title="moyen"),
        ]
        actions = af.plan_actions({"findings": findings}, [open_issue], "architecture")
        capped, deferred = af.cap_actions(actions, 2)
        actionable = [a for a in capped if a["action"] == "create"]
        self.assertEqual(deferred, 1)
        self.assertEqual([a["finding"]["severity"] for a in actionable], ["critical", "medium"])
        self.assertIn("skip", [a["action"] for a in capped])

    def test_merge_architecture_keeps_highest_severity(self):
        low = architecture_finding(severity="low")
        high = architecture_finding(severity="high", title="Titre plus grave")
        merged = af.merge_findings([[low], [high]], "architecture")
        self.assertEqual(len(merged), 1)
        self.assertEqual(merged[0]["severity"], "high")

    def test_cli_accepts_domain_option(self):
        parser = af.build_parser()
        args = parser.parse_args(["plan", "--domain", "architecture", "--findings", "f", "--issues", "i", "--out", "o"])
        self.assertEqual(args.domain, "architecture")
        args = parser.parse_args(["extract", "--input", "i", "--output", "o"])
        self.assertEqual(args.domain, "security")


if __name__ == "__main__":
    unittest.main()
