import hashlib
import json
import sys
import tempfile
import unittest
from datetime import date
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

import security_fix as sf


AUDIT_BODY = """<!-- audit-key:0123456789abcdef -->
- **Règle** : `{rule}`
- **Ancrage** : `{anchor}`
- **Sévérité** : high
- **Confiance** : high
- **Source** : {source}
- **Commit** : `abc123`

### Preuve

Preuve.
"""


def raw_issue(number, **overrides):
    body = overrides.pop("body", AUDIT_BODY.format(rule="agent/test", anchor="a.nix#x", source="agent"))
    base = {
        "number": number,
        "title": "Titre %d" % number,
        "body": body,
        "labels": [{"name": "audit"}, {"name": "security"}],
        "state": "open",
        "html_url": "https://github.com/Logik-Dev/nixos-config/issues/%d" % number,
    }
    base.update(overrides)
    return base


def comment(body, login="github-actions[bot]", user_type="Bot", comment_id=None):
    item = {"body": body, "user": {"login": login, "type": user_type}}
    if comment_id is not None:
        item["id"] = comment_id
    return item


def osv_body(anchor, rule="osv/OSV-2026-1"):
    return AUDIT_BODY.format(rule=rule, anchor=anchor, source="osv")


def plan_fix(issues, diagnostics=None, severity="high", reason="même cause racine"):
    doc = {"action": "fix", "group": {"issues": issues, "severity": severity, "reason": reason}}
    if diagnostics is not None:
        doc["diagnostics"] = diagnostics
    return doc


class ExtractTests(unittest.TestCase):
    def test_extracts_last_fenced_json_block(self):
        raw = """Analyse.
```json
{"action": "none", "diagnostics": []}
```
Correction :
```json
{"action": "fix", "group": {"issues": [1], "severity": "high", "reason": "r"}, "diagnostics": []}
```
"""
        plan = sf.extract_plan(raw)
        self.assertEqual(plan["action"], "fix")
        self.assertEqual(plan["group"]["issues"], [1])

    def test_extracts_raw_json(self):
        plan = sf.extract_plan('{"action":"none","diagnostics":[]}')
        self.assertEqual(plan["action"], "none")

    def test_fails_on_missing_json(self):
        with self.assertRaises(sf.SecurityFixError):
            sf.extract_plan("aucun json ici")

    def test_fails_on_invalid_json_block(self):
        with self.assertRaises(sf.SecurityFixError):
            sf.extract_plan("```json\n{bad}\n```")


class NormalizeIssuesTests(unittest.TestCase):
    def test_body_hash_is_sha256_prefix(self):
        body = "corps de l'issue\n"
        self.assertEqual(sf.body_hash(body), hashlib.sha256(body.encode("utf-8")).hexdigest()[:16])

    def test_flattens_pages_and_drops_pull_requests_and_closed(self):
        pages = [
            [raw_issue(2), raw_issue(1), raw_issue(9, pull_request={"url": "x"})],
            [raw_issue(3, state="closed")],
        ]
        issues = sf.normalize_issues(pages, {}, date(2026, 12, 18))
        self.assertEqual([i["number"] for i in issues], [1, 2])
        self.assertEqual(issues[0]["body_hash"], sf.body_hash(raw_issue(1)["body"]))

    def test_bounds_and_escapes_untrusted_fields(self):
        long_title = "T" * 500
        body = (
            "<!-- security-fix-diagnostic:0123456789abcdef -->\n"
            "<!-- security-fix-failed:0123456789abcdef:2026-12-01 -->\n"
            + "B" * 9000
        )
        labels = [{"name": "label-%d" % i} for i in range(30)]
        issues = sf.normalize_issues(
            [raw_issue(1, title=long_title, body=body, labels=labels)], {}, date(2026, 12, 18)
        )
        issue = issues[0]
        self.assertLessEqual(len(issue["title"]), sf.MAX_TITLE)
        self.assertTrue(issue["title"].endswith("…"))
        self.assertLessEqual(len(issue["body"]), sf.MAX_BODY)
        self.assertTrue(issue["body"].endswith("…"))
        self.assertEqual(issue["body"].count("<!--"), 0)
        self.assertIn("&lt;!--", issue["body"])
        self.assertNotIn("security-fix-diagnostic:0123", issue["body"])
        self.assertLessEqual(len(issue["labels"]), sf.MAX_LABELS)
        self.assertTrue(all(len(name) <= sf.MAX_LABEL for name in issue["labels"]))

    def test_filters_issue_diagnosed_for_current_body_hash(self):
        issue = raw_issue(1)
        h = sf.body_hash(issue["body"])
        comments = {1: [comment("vu"), comment("x <!-- security-fix-diagnostic:%s -->" % h)]}
        issues = sf.normalize_issues([issue], comments, date(2026, 12, 18))
        self.assertEqual(issues, [])

    def test_keeps_issue_when_marker_matches_old_body_hash(self):
        issue = raw_issue(1)
        old_hash = sf.body_hash("ancien corps")
        comments = {1: [comment("<!-- security-fix-diagnostic:%s -->" % old_hash)]}
        issues = sf.normalize_issues([issue], comments, date(2026, 12, 18))
        self.assertEqual(len(issues), 1)

    def test_filters_recent_failure_and_marks_older_failure_notified(self):
        issue = raw_issue(1)
        h = sf.body_hash(issue["body"])
        recent = {1: [comment("<!-- security-fix-failed:%s:2026-12-15 -->" % h)]}
        self.assertEqual(sf.normalize_issues([issue], recent, date(2026, 12, 18)), [])

        edge = {1: [comment("<!-- security-fix-failed:%s:2026-12-11 -->" % h)]}
        issues = sf.normalize_issues([issue], edge, date(2026, 12, 18))
        self.assertEqual(len(issues), 1)
        self.assertTrue(issues[0]["failed_notified"])

        old_hash = sf.body_hash("ancien corps")
        stale = {1: [comment("<!-- security-fix-failed:%s:2026-12-18 -->" % old_hash)]}
        issues = sf.normalize_issues([issue], stale, date(2026, 12, 18))
        self.assertEqual(len(issues), 1)
        self.assertFalse(issues[0]["failed_notified"])

    def test_ignores_markers_from_untrusted_authors(self):
        issue = raw_issue(1)
        h = sf.body_hash(issue["body"])
        cases = [
            comment("<!-- security-fix-diagnostic:%s -->" % h, login="attacker", user_type="User"),
            comment("<!-- security-fix-diagnostic:%s -->" % h, login="github-actions[bot]", user_type="User"),
            comment("<!-- security-fix-diagnostic:%s -->" % h, login="attacker", user_type="Bot"),
            {"body": "<!-- security-fix-diagnostic:%s -->" % h},
            {"body": "<!-- security-fix-diagnostic:%s -->" % h, "user": {"login": "github-actions[bot]"}},
            comment("<!-- security-fix-failed:%s:2026-12-18 -->" % h, login="attacker", user_type="User"),
            comment("<!-- security-fix-failed:%s:2026-12-18 -->" % h, login="github-actions[bot]", user_type="User"),
        ]
        for item in cases:
            with self.subTest(comment=item):
                issues = sf.normalize_issues([issue], {1: [item]}, date(2026, 12, 18))
                self.assertEqual(len(issues), 1)
                self.assertFalse(issues[0]["failed_notified"])

    def test_find_failure_comment_id_only_trusted_matching_hash(self):
        h = sf.body_hash("corps")
        other = sf.body_hash("autre corps")
        pages = [
            [
                comment("<!-- security-fix-failed:%s:2026-12-10 -->" % h, comment_id=10),
                comment(
                    "<!-- security-fix-failed:%s:2026-12-18 -->" % h,
                    login="attacker",
                    user_type="User",
                    comment_id=11,
                ),
            ],
            [
                comment("<!-- security-fix-failed:%s:2026-12-18 -->" % other, comment_id=12),
                comment("<!-- security-fix-failed:%s:2026-12-18 -->" % h, comment_id=13),
                comment("<!-- security-fix-diagnostic:%s -->" % h, comment_id=14),
                comment("<!-- security-fix-failed:%s:2026-12-18 -->" % h, comment_id=15),
            ],
        ]
        self.assertEqual(sf.find_failure_comment_id(pages, h), 15)
        self.assertIsNone(sf.find_failure_comment_id([[comment("rien", comment_id=1)]], h))
        with self.assertRaises(sf.SecurityFixError):
            sf.find_failure_comment_id(pages, "pas-un-hash")

    def test_cli_failure_comment_id_prints_matching_id(self):
        h = sf.body_hash("corps")
        with tempfile.TemporaryDirectory() as tmp:
            tmp = Path(tmp)
            comments_path = tmp / "comments.json"
            comments_path.write_text(
                json.dumps([[comment("<!-- security-fix-failed:%s:2026-12-18 -->" % h, comment_id=42)]]),
                encoding="utf-8",
            )
            from io import StringIO
            from contextlib import redirect_stdout

            out = StringIO()
            with redirect_stdout(out):
                rc = sf.main(
                    ["failure-comment-id", "--comments", str(comments_path), "--hash", h]
                )
            self.assertEqual(rc, 0)
            self.assertEqual(out.getvalue().strip(), "42")

    def test_cli_normalize_reads_comment_directory(self):
        issue = raw_issue(1)
        h = sf.body_hash(issue["body"])
        with tempfile.TemporaryDirectory() as tmp:
            tmp = Path(tmp)
            raw = tmp / "raw.json"
            raw.write_text(json.dumps([[issue]]), encoding="utf-8")
            cdir = tmp / "comments"
            cdir.mkdir()
            (cdir / "1.json").write_text(
                json.dumps([[comment("<!-- security-fix-diagnostic:%s -->" % h)]]),
                encoding="utf-8",
            )
            out = tmp / "issues.json"
            rc = sf.main(
                [
                    "normalize-issues",
                    "--issues",
                    str(raw),
                    "--comments-dir",
                    str(cdir),
                    "--now",
                    "2026-12-18",
                    "--out",
                    str(out),
                ]
            )
            self.assertEqual(rc, 0)
            self.assertEqual(json.loads(out.read_text(encoding="utf-8"))["issues"], [])


class ValidatePlanTests(unittest.TestCase):
    def issues(self, *numbers):
        return {"issues": [{"number": n} for n in numbers]}

    def test_valid_fix_plan(self):
        plan = plan_fix(
            [1, 2],
            diagnostics=[{"issue": 3, "reason": "secret", "suggestion": "rotationner"}],
            severity="critical",
        )
        validated = sf.validate_plan(plan, self.issues(1, 2, 3))
        self.assertEqual(validated["group"]["issues"], [1, 2])
        self.assertEqual(validated["diagnostics"][0]["issue"], 3)

    def test_valid_none_plan_without_group(self):
        plan = {"action": "none", "diagnostics": [{"issue": 1, "reason": "r", "suggestion": "s"}]}
        validated = sf.validate_plan(plan, self.issues(1))
        self.assertEqual(validated["action"], "none")
        self.assertEqual(validated["group"], None)

    def test_none_plan_with_empty_group_allowed(self):
        plan = {"action": "none", "group": None, "diagnostics": []}
        self.assertEqual(sf.validate_plan(plan, self.issues(1))["diagnostics"], [])

    def test_rejects_none_with_nonempty_group(self):
        with self.assertRaises(sf.SecurityFixError):
            sf.validate_plan({"action": "none", "group": {"issues": [1]}, "diagnostics": []}, self.issues(1))

    def test_rejects_group_referencing_unknown_issue(self):
        with self.assertRaises(sf.SecurityFixError):
            sf.validate_plan(plan_fix([1, 4]), self.issues(1))

    def test_rejects_empty_group_and_over_cap(self):
        with self.assertRaises(sf.SecurityFixError):
            sf.validate_plan(plan_fix([]), self.issues(1))
        with self.assertRaises(sf.SecurityFixError):
            sf.validate_plan(plan_fix(list(range(1, 12))), self.issues(*range(1, 12)))

    def test_rejects_duplicate_and_bool_issue_numbers(self):
        with self.assertRaises(sf.SecurityFixError):
            sf.validate_plan(plan_fix([1, 1]), self.issues(1))
        with self.assertRaises(sf.SecurityFixError):
            sf.validate_plan(plan_fix([True]), self.issues(1))

    def test_rejects_unknown_action_severity_and_keys(self):
        with self.assertRaises(sf.SecurityFixError):
            sf.validate_plan(plan_fix([1], severity="urgent"), self.issues(1))
        with self.assertRaises(sf.SecurityFixError):
            sf.validate_plan({"action": "delete", "diagnostics": []}, self.issues(1))
        bad = plan_fix([1])
        bad["extra"] = "x"
        with self.assertRaises(sf.SecurityFixError):
            sf.validate_plan(bad, self.issues(1))

    def test_rejects_diagnostic_on_unknown_issue_and_overlap(self):
        diag = [{"issue": 9, "reason": "r", "suggestion": "s"}]
        with self.assertRaises(sf.SecurityFixError):
            sf.validate_plan(plan_fix([1], diag), self.issues(1))
        overlap = [{"issue": 1, "reason": "r", "suggestion": "s"}]
        with self.assertRaises(sf.SecurityFixError):
            sf.validate_plan(plan_fix([1], overlap), self.issues(1))

    def test_rejects_overlong_text_and_missing_fields(self):
        with self.assertRaises(sf.SecurityFixError):
            sf.validate_plan(plan_fix([1], reason="x" * (sf.MAX_FIELD + 1)), self.issues(1))
        with self.assertRaises(sf.SecurityFixError):
            sf.validate_plan(
                plan_fix([2], [{"issue": 1, "reason": "r"}]),
                self.issues(1, 2),
            )
        with self.assertRaises(sf.SecurityFixError):
            sf.validate_plan(plan_fix([1], [{"issue": 2, "reason": "r", "suggestion": ""}]), self.issues(2))

    def test_cli_extract_then_validate(self):
        raw = "```json\n" + json.dumps(plan_fix([1])) + "\n```\n"
        with tempfile.TemporaryDirectory() as tmp:
            tmp = Path(tmp)
            agent_out = tmp / "agent.out"
            agent_out.write_text(raw, encoding="utf-8")
            plan_path = tmp / "plan.json"
            validated_path = tmp / "validated.json"
            issues_path = tmp / "issues.json"
            issues_path.write_text(json.dumps(self.issues(1)), encoding="utf-8")
            self.assertEqual(
                sf.main(["extract", "--input", str(agent_out), "--out", str(plan_path)]), 0
            )
            self.assertEqual(
                sf.main(
                    [
                        "validate-plan",
                        "--plan",
                        str(plan_path),
                        "--issues",
                        str(issues_path),
                        "--out",
                        str(validated_path),
                    ]
                ),
                0,
            )
            self.assertEqual(json.loads(validated_path.read_text(encoding="utf-8"))["action"], "fix")


class OsvPackagesTests(unittest.TestCase):
    def issue(self, number, body, labels):
        return {"number": number, "title": "I%d" % number, "body": body, "labels": labels}

    def osv_issue(self, number, anchor):
        return self.issue(number, osv_body(anchor), ["audit", "security", "source:osv"])

    def agent_issue(self, number):
        return self.issue(
            number,
            AUDIT_BODY.format(rule="agent/test", anchor="a.nix#x", source="agent"),
            ["audit", "security", "source:agent"],
        )

    def doc(self, *issues):
        return {"issues": list(issues)}

    def test_extracts_cargo_lock_packages_and_marks_osv_only(self):
        doc = self.doc(
            self.osv_issue(1, "modules/features/tools/Cargo.lock:serde@1.0.0"),
            self.osv_issue(2, "modules/features/tools/Cargo.lock:clap@4.0.0"),
            self.agent_issue(3),
        )
        result = sf.osv_packages(doc, plan_fix([1, 2]))
        self.assertEqual(
            result["packages"],
            [
                {"name": "clap", "issues": [2]},
                {"name": "serde", "issues": [1]},
            ],
        )
        self.assertEqual(result["diagnostics"], [])
        self.assertTrue(result["osv_only"])

    def test_non_osv_group_is_not_osv_only(self):
        doc = self.doc(
            self.osv_issue(1, "modules/features/tools/Cargo.lock:serde@1.0.0"),
            self.agent_issue(2),
        )
        result = sf.osv_packages(doc, plan_fix([1, 2]))
        self.assertEqual(result["packages"][0]["issues"], [1])
        self.assertFalse(result["osv_only"])

    def test_package_lock_json_is_unsupported(self):
        doc = self.doc(self.osv_issue(1, "modules/features/dev/kaneo-mcp/package-lock.json:foo@1.0.0"))
        result = sf.osv_packages(doc, plan_fix([1]))
        self.assertEqual(result["packages"], [])
        self.assertEqual(len(result["diagnostics"]), 1)
        self.assertEqual(result["diagnostics"][0]["issue"], 1)
        self.assertIn("Cargo.lock", result["diagnostics"][0]["reason"])
        self.assertTrue(result["osv_only"])

    def test_missing_or_invalid_anchor_is_diagnosed(self):
        no_anchor = self.issue(1, "corps sans ancrage", ["audit", "security", "source:osv"])
        bad_anchor = self.osv_issue(2, "modules/features/tools/Cargo.lock:../evil@1")
        result = sf.osv_packages(self.doc(no_anchor, bad_anchor), plan_fix([1, 2]))
        self.assertEqual(result["packages"], [])
        self.assertEqual(sorted(d["issue"] for d in result["diagnostics"]), [1, 2])

    def test_duplicate_package_accumulates_issues(self):
        doc = self.doc(
            self.osv_issue(1, "modules/features/tools/Cargo.lock:serde@1.0.0"),
            self.osv_issue(2, "modules/features/tools/Cargo.lock:serde@1.0.0"),
        )
        result = sf.osv_packages(doc, plan_fix([1, 2]))
        self.assertEqual(result["packages"], [{"name": "serde", "issues": [1, 2]}])


class RenderTests(unittest.TestCase):
    def issues(self):
        return {
            "issues": [
                {
                    "number": 1,
                    "title": "Titre <!-- security-fix-failed:deadbeefdeadbeef:2026-12-18 --> " + "x" * 400,
                    "body": "corps",
                    "labels": ["audit", "security"],
                    "state": "open",
                    "body_hash": "0123456789abcdef",
                    "failed_notified": False,
                },
                {
                    "number": 2,
                    "title": "Second",
                    "body": "corps",
                    "labels": ["audit", "security"],
                    "state": "open",
                    "body_hash": "fedcba9876543210",
                    "failed_notified": False,
                },
            ]
        }

    def test_render_diagnostic_has_single_live_marker_and_escapes_text(self):
        text = sf.render_diagnostic(
            1,
            "0123456789abcdef",
            "Motif <!-- security-fix-diagnostic:deadbeefdeadbeef -->\n" + "r" * 1000,
            "Suggestion <script> " + "s" * 1000,
        )
        self.assertIn("Diagnostic", text)
        self.assertIn("<!-- security-fix-diagnostic:0123456789abcdef -->", text)
        self.assertEqual(text.count("<!--"), 1)
        self.assertIn("&lt;!--", text)
        self.assertNotIn("<script>", text)
        self.assertLessEqual(len(text), 1800)
        self.assertTrue(text.rstrip().endswith("-->"))

    def test_render_failure_marker_and_date(self):
        text = sf.render_failure(1, "0123456789abcdef", "2026-12-18")
        self.assertIn("<!-- security-fix-failed:0123456789abcdef:2026-12-18 -->", text)
        self.assertEqual(text.count("<!--"), 1)
        with self.assertRaises(sf.SecurityFixError):
            sf.render_failure(1, "not-a-hash", "2026-12-18")

    def test_render_pr_body_lists_each_fixes_and_escapes_titles(self):
        plan = plan_fix([2, 1], reason="cause <!-- security-fix-failed:deadbeefdeadbeef:2026-12-18 -->")
        body = sf.render_pr_body(self.issues(), plan)
        self.assertEqual(body.count("Fixes #1"), 1)
        self.assertEqual(body.count("Fixes #2"), 1)
        self.assertNotIn("<!--", body)
        self.assertIn("&lt;!--", body)
        self.assertNotIn("<script>", body)
        self.assertIn("nix flake check", body)

    def test_render_cli_outputs_files(self):
        plan = plan_fix([1], diagnostics=[{"issue": 2, "reason": "r", "suggestion": "s"}])
        with tempfile.TemporaryDirectory() as tmp:
            tmp = Path(tmp)
            issues_path = tmp / "issues.json"
            plan_path = tmp / "plan.json"
            issues_path.write_text(json.dumps(self.issues()), encoding="utf-8")
            plan_path.write_text(json.dumps(plan), encoding="utf-8")
            diag_out = tmp / "diag.md"
            pr_out = tmp / "pr.md"
            fail_out = tmp / "fail.md"
            self.assertEqual(
                sf.main(
                    [
                        "render-diagnostic",
                        "--issues",
                        str(issues_path),
                        "--diagnostics",
                        str(plan_path),
                        "--issue",
                        "2",
                        "--out",
                        str(diag_out),
                    ]
                ),
                0,
            )
            self.assertEqual(
                sf.main(
                    [
                        "render-failure",
                        "--issues",
                        str(issues_path),
                        "--issue",
                        "1",
                        "--date",
                        "2026-12-18",
                        "--out",
                        str(fail_out),
                    ]
                ),
                0,
            )
            self.assertEqual(
                sf.main(
                    [
                        "render-pr-body",
                        "--issues",
                        str(issues_path),
                        "--plan",
                        str(plan_path),
                        "--out",
                        str(pr_out),
                    ]
                ),
                0,
            )
            self.assertIn("<!-- security-fix-diagnostic:fedcba9876543210 -->", diag_out.read_text(encoding="utf-8"))
            self.assertIn("<!-- security-fix-failed:0123456789abcdef:2026-12-18 -->", fail_out.read_text(encoding="utf-8"))
            self.assertIn("Fixes #1", pr_out.read_text(encoding="utf-8"))


class WorkflowInvariantTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        path = Path(__file__).resolve().parents[2] / ".github" / "workflows" / "security-fix.yml"
        cls.text = path.read_text(encoding="utf-8")

    def test_never_labels_automerge_or_merges(self):
        self.assertNotIn("automerge", self.text)
        self.assertNotIn("gh pr merge", self.text)
        self.assertIn("--label security-fix", self.text)

    def test_dispatches_ci_after_pr_creation(self):
        self.assertIn("gh workflow run ci.yml", self.text)
        self.assertIn("-f pr=", self.text)

    def test_contains_required_guards_and_gates(self):
        self.assertIn("OPENCODE_DISABLE_PROJECT_CONFIG: \"1\"", self.text)
        self.assertIn("security-fix-main", self.text)
        self.assertIn("cancel-in-progress: false", self.text)
        self.assertIn("security-fix-guard.sh", self.text)
        self.assertIn("trusted-scripts", self.text)
        self.assertIn("cargo update -p", self.text)
        self.assertIn("nix flake check", self.text)

    def test_fix_is_read_only_and_publish_is_a_fresh_trusted_job(self):
        fix_section = self.text.split("  fix:\n", 1)[1].split("\n  publish:\n", 1)[0]
        publish_section = self.text.split("  publish:\n", 1)[1]
        self.assertIn("contents: read", fix_section)
        for permission in (
            "contents: write",
            "pull-requests: write",
            "actions: write",
            "issues: write",
        ):
            self.assertNotIn(permission, fix_section)
            self.assertIn(permission, publish_section)
        self.assertNotIn("nix fmt", publish_section)
        self.assertNotIn("nix flake check", publish_section)
        self.assertIn("publish-trusted-scripts", publish_section)
        self.assertIn("git apply --check --index", publish_section)
        self.assertIn("security-fix-guard.sh", publish_section)

    def test_failure_marker_is_refreshed_on_failed_retry(self):
        self.assertIn("failure-comment-id", self.text)
        self.assertIn("--method PATCH", self.text)
        self.assertNotIn("échec déjà signalé", self.text)


if __name__ == "__main__":
    unittest.main()
