import tempfile
import unittest
from pathlib import Path

from scripts import module_boundaries

ROOT = Path(__file__).resolve().parents[1]


class ModuleBoundariesTest(unittest.TestCase):
    def test_the_repository_keeps_its_boundaries(self) -> None:
        base, problems = module_boundaries.base_baseline(ROOT)
        self.assertEqual(problems + module_boundaries.problems(ROOT, base), [])

    def test_the_formula_parser_cannot_be_used_without_its_limits(self):
        with tempfile.TemporaryDirectory() as folder:
            file = Path(folder, "liquid/app/lib/src/workspace/math_block.dart")
            file.parent.mkdir(parents=True)
            file.write_text("import 'package:flutter_math_fork/tex.dart';")
            self.assertTrue(module_boundaries.dart_area_edges(Path(folder))[1])
