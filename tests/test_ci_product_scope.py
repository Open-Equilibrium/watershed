import itertools
import json
import os
import subprocess
import sys
import tomllib
import unittest

import test_ci_main as main
from test_ci_toolchain_contract import ROOT, jobs, step_run, workflow_text

SCRIPT = ROOT / "scripts" / "ci-product-scope.mjs"
JOBS = ("tooling", "rust", "meta_harness", "flutter", "macos_app", "installer")
EVERY, LIQUID = set(JOBS), {"tooling", "rust", "flutter", "macos_app"}
JOB_GROUPS = {job: group for group, jobs_of in main.JOBS_OF.items() for job in jobs_of}
MACOS = {"macos_rust": {"rust", "installer"}, "macos_liquid": {"flutter", "macos_app"}}
GROUPS = {"linux_rust": {"rust"}, "linux_flutter": {"flutter"}, "windows": {"meta_harness"}, **MACOS}
CASES = (
    (set(), "AGENTS.md .agents/skills/git/SKILL.md .codex/agents/worker.toml"),
    ({"tooling"}, "README.md docs/AGENTS.md docs/design/tokens.css docs/page.md.rs liquid/README.md tests/test_fixture.py "
                  "scripts/check-html-render.mjs scripts/design_tokens.py scripts/module_boundaries.py scripts/module_cycles.txt scripts/mac_check.py scripts/native_test_failures.py .github/dependabot.yml"),
    ({"tooling", "flutter"}, "liquid/app/test/main_test.dart liquid/app/benchmarks/chat_scroll.dart liquid/app/linux/runner/main.cc scripts/package_liquid_deb.py scripts/logo-icons.mjs"),
    ({"tooling", "macos_app"}, "liquid/app/macos/Runner/AppDelegate.swift tests/test_macos_app_worker.py scripts/check_release_bundle.py"),
    ({"tooling", "flutter", "macos_app"}, "liquid/app/lib/main.dart liquid/app/pubspec.lock liquid/app/hook/build.dart liquid/viewers.lock scripts/install-viewers.mjs"),
    ({"tooling", "installer"}, "meta-harness/install.sh tests/test_meta_harness_install.py"),
    ({"tooling", "installer", "rust", "meta_harness"}, "scripts/package-meta-harness.mjs scripts/package_meta_harness.py"),
    (LIQUID, "liquid/liquid-core/src/lib.rs liquid/liquid-core/README.md liquid/liquid-bridge-library/rust-toolchain.toml"),
    ({"tooling", "rust", "macos_app", "meta_harness"}, "liquid/liquid-cli/src/main.rs"),
    ({"tooling", "rust", "meta_harness"}, "meta-harness/meta-harness-cli/src/main.rs meta-harness/meta-harness-launcher/src/main.rs"),
    ({"tooling", "rust"}, "tests/fixtures/small.sqlite"),
    (LIQUID | {"meta_harness"}, "liquid/liquid-cli/skills/liquid-apps/SKILL.md meta-harness/meta-harness-core/src/lib.rs shared/visible-text/src/lib.rs shared/plain-files/src/lib.rs shared/stored-words/src/lib.rs "
                               "liquid/liquid-channel/src/lib.rs liquid/liquid-app-runtime/src/sdk/view.js"),
    (EVERY, "meta-harness/t3.lock Cargo.lock rust-toolchain.toml package.json .github/workflows/ci.yml "
            "scripts/run-python.mjs scripts/ci-product-scope.mjs scripts/gate.mjs scripts/new.py scripts/check-new.mjs "
            "AGENTS.md.old .codex-tools/helper.mjs src/page.md.rs liquid-tools/helper.mjs"),
)


def classify(*changes: list[str]) -> list[set[str]]:
    program = (f"import {{ classify }} from {json.dumps(SCRIPT.as_uri())};"
               "console.log(JSON.stringify(JSON.parse(process.argv[1]).map(classify)));")
    result = subprocess.run(["node", "--input-type=module", "-e", program, json.dumps(changes)],
                            capture_output=True, text=True, check=True)
    return [{job for job, selected in outputs.items() if selected} for outputs in json.loads(result.stdout)]


class CiProductScopeTest(unittest.TestCase):
    def test_paths_select_only_the_jobs_they_can_affect(self) -> None:
        paths = [(path, expected) for expected, group in CASES for path in group.split()]
        for (path, expected), selected in zip(paths, classify(*([path] for path, _ in paths))):
            with self.subTest(path=path):
                self.assertEqual(selected, expected)
        self.assertEqual(classify(["liquid/app/lib/main.dart", "meta-harness/meta-harness-cli/src/main.rs"]),
                         [{"tooling", "flutter", "macos_app", "rust", "meta_harness"}])

    def test_a_crate_change_selects_every_dependent_crates_jobs(self) -> None:
        with (ROOT / "Cargo.toml").open("rb") as manifest:
            workspace = tomllib.load(manifest)["workspace"]
        crates = {}
        for member in workspace["members"]:
            with (ROOT / member / "Cargo.toml").open("rb") as manifest:
                package = tomllib.load(manifest)
            uses = {}
            for owner, table in itertools.product((package, *package.get("target", {}).values()),
                                                  ("dependencies", "build-dependencies", "dev-dependencies")):
                for name, spec in owner.get(table, {}).items():
                    spec = workspace["dependencies"][name] if isinstance(spec, dict) and spec.get("workspace") else spec
                    if isinstance(spec, dict) and "path" in spec:
                        uses.setdefault(name, set()).add(table)
            crates[package["package"]["name"]] = (member, uses)
        selected = dict(zip(crates, classify(*([f"{member}/src/lib.rs"] for member, _ in crates.values()))))
        self.assertIn("meta-harness-core", crates["liquid_bridge"][1])
        for dependent, (_, uses) in crates.items():
            for name, tables in uses.items():
                needed = selected[dependent] if tables - {"dev-dependencies"} else {"rust"}
                with self.subTest(crate=name, dependent=dependent):
                    self.assertLessEqual(needed, selected[name])

class CiGateVerdictTest(unittest.TestCase):
    def test_required_checks_pass_only_when_every_selected_job_passed(self) -> None:
        workflow = workflow_text()
        self.assertEqual(step_run(workflow, "Classify changes"), "node scripts/ci-product-scope.mjs")
        self.assertIn("          GH_TOKEN: ${{ (github.event_name == 'push' || github.event.pull_request.head.repo.full_name == github.repository)"
                      " && github.token || '' }}", jobs(workflow)["scope"])
        self.assertEqual([line.split(" #")[0] for line in jobs(workflow)["scope"][1:5]],
                         ["    permissions:", "      contents: read", "      actions: read", "      pull-requests: read"])
        for name, scope in JOB_GROUPS.items():
            self.assertIn(f"      {scope}: ${{{{ steps.scope.outputs.{scope} }}}}", jobs(workflow)["scope"])
            self.assertIn(f"    if: needs.scope.outputs.{scope} == 'true'", jobs(workflow)[name])
        gates = jobs(workflow)["gates"]
        for line in ("    name: Gates (${{ matrix.os }}) [${{ github.event_name }}]", "    if: always()",
                     "        os: [ubuntu-24.04, xcode-27]", f"    needs: [scope, {', '.join(JOB_GROUPS)}]"):
            self.assertIn(line, gates)
        command = step_run(workflow, "Require every selected job")

        def passes(results: dict[str, str], selected: set[str], scope: str = "success") -> bool:
            needs = {"scope": {"result": scope, "outputs": {key: str(key in selected).lower() for key in (*JOBS, *GROUPS)}}}
            needs.update((job, {"result": results.get(job, "success")}) for job in JOB_GROUPS)
            return subprocess.run([sys.executable, "-c", command], capture_output=True, timeout=10,
                                  env={**os.environ, "NEEDS": json.dumps(needs)}).returncode == 0

        every = EVERY | set(GROUPS)
        self.assertTrue(passes({}, every))
        self.assertTrue(passes(dict.fromkeys(JOB_GROUPS, "skipped"), set()))
        self.assertFalse(passes({}, every, scope="failure"))
        for job, scope in JOB_GROUPS.items():
            with self.subTest(job=job):
                self.assertTrue(passes({job: "skipped"}, every - {scope}))
                for result in ("skipped", "failure", "cancelled"):
                    self.assertFalse(passes({job: result}, every))


if __name__ == "__main__":
    unittest.main()
