import json
import os
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch
from git_fixture import REPOSITORY_VARIABLES, git_environment
from test_m1_validation_contract import ROOT, tracked

LIST = ["node", ROOT / "scripts/list-tracked-files.mjs"]


class TrackedFiles(unittest.TestCase):
    def setUp(self):
        self.repo = Path(self.enterContext(tempfile.TemporaryDirectory())).resolve()

    def test_base_includes_untracked_and_renamed_dart_files(self):
        leaf = self.repo / "liquid/app/test/a_test.dart"
        leaf.parent.mkdir(parents=True)
        (self.repo / "scripts").mkdir()
        for script in ("gate.mjs", "ci-product-scope.mjs", "ci-main.mjs", "flutter-tests.mjs"):
            (self.repo / "scripts" / script).write_bytes((ROOT / "scripts" / script).read_bytes())
        def run(*cmd):
            return subprocess.check_output(cmd, cwd=self.repo, env=git_environment())
        run("git", "init", "-q")
        gate = ["node", "scripts/gate.mjs", "--plan", "HEAD"]
        leaf.with_name("b_test.dart").write_text("import 'shared_test.dart';")
        run("git", "add", ".")
        run("git", "-c", "user.name=Fixture", "-c", "user.email=test@example.com", "commit", "-qm", "base")
        leaf.touch()
        self.assertEqual(json.loads(run(*gate))["flutter"], ["test/a_test.dart"])
        leaf.rename(leaf.with_name("shared_test.dart"))
        self.assertEqual(json.loads(run(*gate))["flutter"], ["test"])
        leaf.with_name("shared_test.dart").unlink()
        leaf.with_name("b_test.dart").rename(self.repo / "README.md")
        self.assertEqual(json.loads(run(*gate))["flutter"], ["test"])

    def test_only_regular_tracked_product_paths(self):
        with patch.dict(os.environ, dict.fromkeys(REPOSITORY_VARIABLES, "caller")):
            env = git_environment()
        self.assertFalse(set(REPOSITORY_VARIABLES).intersection(env))
        safe = ["-leading.md", "unicodé.md", "docs/AGENTS.md", ".codex-tools/product.md"]
        safe += [] if os.name == "nt" else ["line\nbreak.md"]
        names = safe + ["AGENTS.md", ".agents/a.md", ".codex/a.md", "secrets/a.md", "hard.md", "link/a.md"]
        for name in names + ["untracked.md", "other/a.md"]:
            path = self.repo / name
            path.parent.mkdir(exist_ok=True)
            path.touch()
        subprocess.check_call(["git", "init", "-q"], cwd=self.repo, env=env)
        subprocess.check_call(["git", "add", "-f", "--", *names], cwd=self.repo, env=env)
        self.assertCountEqual(json.loads(subprocess.check_output([*LIST, "*.md"], cwd=self.repo, env=env)), names)
        os.link(self.repo / "hard.md", self.repo / "alias")
        (self.repo / "link/a.md").unlink()
        (self.repo / "link").rmdir()
        if os.name != "nt":
            (self.repo / "link").symlink_to("other")
        self.assertCountEqual(tracked(self.repo), [self.repo / name for name in safe])
        with patch("subprocess.check_output", return_value=b"bad-\xff.md\0-leading.md\0"):
            self.assertEqual(list(tracked(self.repo)), [self.repo / "-leading.md"])

    def test_git_failure_keeps_diagnostics_and_status(self):
        env = git_environment() | {"GIT_DIR": str(self.repo)}
        expected = subprocess.run(["git", "ls-files", "-z", "--"], env=env, capture_output=True)
        result = subprocess.run(LIST, env=env, capture_output=True)
        self.assertNotEqual(result.returncode, 0)
        self.assertEqual((result.returncode, result.stderr), (expected.returncode, expected.stderr))
