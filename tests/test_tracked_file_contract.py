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
