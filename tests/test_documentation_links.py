import os
import re
import shlex
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

from test_ci_toolchain_contract import field, step_lines, step_run, workflow_text

MAIN = "https://github.com/Open-Equilibrium/watershed/blob/main"
UNREACHABLE = {name: "http://127.0.0.1:9" for name in ("https_proxy", "http_proxy", "HTTPS_PROXY", "HTTP_PROXY")}


@unittest.skipUnless(shutil.which("lychee") or os.environ.get("GITHUB_ACTIONS"), "lychee is not installed")
class DocumentationLinks(unittest.TestCase):
    def checked(self, step: str, job: str, link: str) -> tuple[int, str]:
        workflow = workflow_text()
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder).resolve()
            (root / "docs").mkdir()
            (root / "docs/guide.md").write_text("# Guide\n\n## Good part\n", encoding="utf-8")
            (root / "page.md").write_text(f"[link]({link})\n", encoding="utf-8")
            own = field(step_lines(workflow, "Check documentation links", "checks"), "OWN_LINKS")
            own = own.strip("'").replace("${{ github.workspace }}", str(root))
            command = re.search(r"\blychee .*", step_run(workflow, step, job))[0]
            words = [own if word in ("$OWN_LINKS", "$env:OWN_LINKS") else word for word in shlex.split(command)]
            words = [word for word in words if word != "@docs"] + ["page.md"]
            done = subprocess.run(words, cwd=root, env={**os.environ, **UNREACHABLE}, capture_output=True, text=True, timeout=60)
            return done.returncode, done.stdout + done.stderr

    def test_a_link_to_main_is_checked_in_the_checkout(self) -> None:
        for path, code, said in (("docs/guide.md", 0, "1 OK"), ("docs/guide.md#good-part", 0, "1 OK"),
                                 ("docs/gone.md", 2, "File not found"), ("docs/guide.md#gone", 2, "Cannot find fragment")):
            with self.subTest(path=path):
                found, output = self.checked("Check documentation links", "checks", f"{MAIN}/{path}")
                self.assertEqual(found, code, output)
                self.assertIn(said, output)

    def test_only_links_to_other_places_go_over_the_network(self) -> None:
        for link, code in ((f"{MAIN}/docs/guide.md", 0), ("https://www.rust-lang.org/", 2),
                           ("https://github.com/Open-Equilibrium/watershed/releases", 2)):
            with self.subTest(link=link):
                found, output = self.checked("Check external links", "links", link)
                self.assertEqual(found, code, output)
        self.assertIsNotNone(re.search(r"env: \*own-links", "\n".join(step_lines(workflow_text(), "Check external links", "links"))))


if __name__ == "__main__":
    unittest.main()
