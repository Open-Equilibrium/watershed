import os
import re
import shlex
import shutil
import subprocess
import tempfile
import threading
import unittest
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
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

    def external(self, answers: dict[str, list[int]]) -> tuple[int, list[str], str]:
        class Site(BaseHTTPRequestHandler):
            def do_GET(self) -> None:
                left = answers[self.path]
                self.send_response(left.pop(0) if len(left) > 1 else left[0])
                self.end_headers()

            def log_message(self, *_: object) -> None:
                pass

        with ThreadingHTTPServer(("127.0.0.1", 0), Site) as site, tempfile.TemporaryDirectory() as folder:
            threading.Thread(target=site.serve_forever, daemon=True).start()
            root = Path(folder)
            (root / "page.md").write_text("".join(f"<http://127.0.0.1:{site.server_port}{path}>\n" for path in answers), encoding="utf-8")
            for name, body in (("node", 'if [ "$1" = -e ]; then cat; else printf page.md; fi'), ("sleep", 'echo "$1" >> waits')):
                (root / name).write_text(f"#!/bin/sh\n{body}\n", encoding="utf-8")
                (root / name).chmod(0o755)
            env = {**os.environ, "PATH": f"{root}{os.pathsep}{os.environ['PATH']}", "OWN_LINKS": "^none$ none", "RUNNER_TEMP": folder}
            done = subprocess.run(["bash", "-eo", "pipefail", "-c", step_run(workflow_text(), "Check external links", "links")],
                                  cwd=root, env=env, capture_output=True, text=True, timeout=60)
            site.shutdown()
            waits = root / "waits"
            return done.returncode, waits.read_text().split() if waits.exists() else [], done.stdout + done.stderr

    def test_only_faults_that_pass_are_checked_again_after_real_waits(self) -> None:
        for answers, code, waits in (({"/": [200]}, 0, []), ({"/": [503, 502, 200]}, 0, ["10", "30"]),
                                     ({"/": [503]}, 1, ["10", "30", "60", "0"]), ({"/": [404]}, 1, []),
                                     ({"/down": [503], "/gone": [404]}, 1, [])):
            with self.subTest(answers=answers):
                found = self.external({path: list(codes) for path, codes in answers.items()})
                self.assertEqual(found[:2], (code, waits), found[2])


if __name__ == "__main__":
    unittest.main()
