import subprocess
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
PLAIN = 'export default () => <p>a</p>;'


class CssPages(unittest.TestCase):

    def test_the_output_never_replaces_an_app(self):
        with tempfile.TemporaryDirectory() as folder:
            out = Path(folder, "out")
            app = out / "work/p001"
            app.mkdir(parents=True)
            (app / "app.ts").write_text('import { app } from "liquid:app"; export default app({});')
            (app / "ui.tsx").write_text(PLAIN)
            link = Path(folder, "link")
            link.symlink_to(out)
            for target in [out, link, app]:
                result = subprocess.run(["node", "scripts/css-pages.mjs", app.parent, "--out", target],
                                        cwd=ROOT, capture_output=True, text=True, timeout=30)
                self.assertEqual(result.returncode, 2, result.stderr)
                self.assertIn("overwrite", result.stderr)
                self.assertEqual((app / "ui.tsx").read_text(), PLAIN)
