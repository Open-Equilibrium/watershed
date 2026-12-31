import unittest
from pathlib import Path

from scripts import app_and_core


class AppAndCore(unittest.TestCase):
    def test_the_app_uses_the_whole_bridge_and_repeats_no_sentence(self):
        self.assertEqual(app_and_core.problems(Path.cwd()), [])
