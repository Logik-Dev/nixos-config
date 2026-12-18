import os
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

GUARD = Path(__file__).resolve().parents[1] / "security-fix-guard.sh"


class GuardTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.repo = Path(self.tmp.name) / "repo"
        self.repo.mkdir()
        self.home = Path(self.tmp.name) / "home"
        self.home.mkdir()
        self.env = {
            "PATH": os.environ.get("PATH", "/usr/bin:/bin"),
            "HOME": str(self.home),
            "GIT_CONFIG_NOSYSTEM": "1",
            "GIT_CONFIG_GLOBAL": os.devnull,
        }
        self.git("init", "-q", "-b", "main")
        self.files = {
            ".github/workflows/old.yml": "name: old\n",
            "scripts/ci-old.sh": "#!/usr/bin/env bash\n",
            "scripts/github-bootstrap.sh": "#!/usr/bin/env bash\n",
            "modules/features/dev/_opencode-settings.nix": "{ }\n",
            "secrets/hosts/hyper/test.age": "age\n",
            "README.md": "readme\n",
            "flake.nix": "{ }\n",
            "modules/features/security/foo.nix": "{ }\n",
            "modules/hosts/hyper/configuration.nix": "{ }\n",
            "scripts/ordinary.sh": "#!/usr/bin/env bash\n",
            "scripts/tests/test_x.py": "pass\n",
            "modules/features/tools/crate/src/lib.rs": "\n",
            "docs/page.md": "page\n",
        }
        for rel, content in self.files.items():
            self.write(rel, content)
        self.git("add", "-A")
        self.git(
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.com",
            "commit",
            "-q",
            "-m",
            "init",
        )

    def git(self, *args):
        return subprocess.run(
            ["git", "-C", str(self.repo)] + list(args),
            check=True,
            capture_output=True,
            text=True,
            env=self.env,
        )

    def write(self, rel, content):
        path = self.repo / rel
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(content, encoding="utf-8")

    def reset(self):
        self.git("reset", "--hard", "-q", "HEAD")
        self.git("clean", "-fdxq")

    def run_guard(self):
        return subprocess.run(
            [shutil.which("bash") or "bash", str(GUARD)],
            cwd=str(self.repo),
            capture_output=True,
            text=True,
            env=self.env,
        )

    def test_no_changes_exits_2(self):
        result = self.run_guard()
        self.assertEqual(result.returncode, 2, result.stderr)

    def test_allows_all_editable_paths_including_special_names(self):
        self.write("README.md", "changed\n")
        self.write("flake.nix", "{ a = 1; }\n")
        self.write("modules/features/security/foo.nix", "{ a = 2; }\n")
        self.write("modules/hosts/hyper/configuration.nix", "{ b = 1; }\n")
        self.write("scripts/ordinary.sh", "echo changed\n")
        self.write("scripts/tests/test_x.py", "assert True\n")
        self.write("modules/features/tools/crate/src/lib.rs", "fn main() {}\n")
        self.write("docs/page.md", "changed\n")
        self.write("docs/résumé avec espace.md", "nouveau\n")
        result = self.run_guard()
        self.assertEqual(result.returncode, 0, result.stderr)
        paths = set(result.stdout.splitlines())
        self.assertEqual(
            paths,
            {
                "README.md",
                "flake.nix",
                "modules/features/security/foo.nix",
                "modules/hosts/hyper/configuration.nix",
                "scripts/ordinary.sh",
                "scripts/tests/test_x.py",
                "modules/features/tools/crate/src/lib.rs",
                "docs/page.md",
                "docs/résumé avec espace.md",
            },
        )

    def test_staged_changes_are_checked(self):
        self.write("README.md", "staged\n")
        self.git("add", "README.md")
        result = self.run_guard()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(result.stdout.splitlines(), ["README.md"])

    def test_rejects_each_forbidden_path(self):
        cases = [
            (".github/workflows/old.yml", "modify", None),
            (".github/workflows/new.yml", "create", "new\n"),
            ("scripts/ci-old.sh", "modify", None),
            ("scripts/ci-new.sh", "create", "#!/bin/sh\n"),
            ("scripts/github-bootstrap.sh", "modify", None),
            ("modules/features/dev/_opencode-settings.nix", "modify", None),
            ("secrets/hosts/hyper/test.age", "modify", None),
            ("secrets/new.age", "create", "age\n"),
        ]
        for rel, action, content in cases:
            with self.subTest(path=rel):
                self.reset()
                if action == "modify":
                    self.write(rel, (self.repo / rel).read_text(encoding="utf-8") + "# mod\n")
                else:
                    self.write(rel, content)
                result = self.run_guard()
                self.assertEqual(result.returncode, 3, result.stdout + result.stderr)
                self.assertIn(rel, result.stderr)

    def test_rejects_deletion_of_forbidden_file(self):
        (self.repo / ".github/workflows/old.yml").unlink()
        result = self.run_guard()
        self.assertEqual(result.returncode, 3, result.stdout + result.stderr)
        self.assertIn(".github/workflows/old.yml", result.stderr)

    def test_rejects_rename_from_forbidden_to_allowed(self):
        self.git("mv", "modules/features/dev/_opencode-settings.nix", "docs/settings.md")
        result = self.run_guard()
        self.assertEqual(result.returncode, 3, result.stdout + result.stderr)
        self.assertIn("modules/features/dev/_opencode-settings.nix", result.stderr)

    def test_rejects_rename_from_allowed_to_forbidden(self):
        self.git("mv", "README.md", "secrets/README.md")
        result = self.run_guard()
        self.assertEqual(result.returncode, 3, result.stdout + result.stderr)
        self.assertIn("secrets/README.md", result.stderr)

    def test_reports_only_forbidden_paths_on_stderr(self):
        self.write("README.md", "ok\n")
        self.write("scripts/ci-bad.sh", "bad\n")
        result = self.run_guard()
        self.assertEqual(result.returncode, 3)
        self.assertIn("scripts/ci-bad.sh", result.stderr)
        self.assertNotIn("README.md", result.stderr)


if __name__ == "__main__":
    unittest.main()
