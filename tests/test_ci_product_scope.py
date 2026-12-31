import itertools
import json
import os
import subprocess
import sys
import tempfile
import tomllib
import unittest
from datetime import datetime, timezone
from pathlib import Path

import test_ci_main as main
from git_fixture import git_environment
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
    ({"tooling", "flutter"}, "liquid/app/test/main_test.dart liquid/app/integration_test/app_test.dart liquid/app/linux/runner/main.cc scripts/package_liquid_deb.py scripts/logo-icons.mjs"),
    ({"tooling", "macos_app"}, "liquid/app/macos/Runner/AppDelegate.swift tests/test_macos_app_worker.py scripts/check_release_bundle.py"),
    ({"tooling", "flutter", "macos_app"}, "liquid/app/lib/main.dart liquid/app/pubspec.lock liquid/app/hook/build.dart"),
    ({"tooling", "installer"}, "meta-harness/install.sh tests/test_meta_harness_install.py"),
    ({"tooling", "installer", "rust", "meta_harness"}, "scripts/package-meta-harness.mjs scripts/package_meta_harness.py"),
    (LIQUID, "liquid/liquid-core/src/lib.rs liquid/liquid-core/README.md liquid/liquid-bridge-library/rust-toolchain.toml"),
    ({"tooling", "rust", "macos_app", "meta_harness"}, "liquid/liquid-cli/src/main.rs"),
    ({"tooling", "rust", "meta_harness"}, "meta-harness/meta-harness-cli/src/main.rs meta-harness/meta-harness-launcher/src/main.rs"),
    ({"tooling", "rust"}, "tests/fixtures/small.sqlite"),
    (LIQUID | {"meta_harness"}, "liquid/liquid-cli/skills/liquid-apps/SKILL.md meta-harness/meta-harness-core/src/lib.rs shared/visible-text/src/lib.rs "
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

    def test_each_event_compares_against_its_base_and_fails_without_one(self) -> None:
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)

            def git(*args: str) -> str:
                return subprocess.run(["git", "-C", str(root / "repo"), *args], check=True, capture_output=True,
                                      text=True, env=git_environment()).stdout.strip()

            def commit(name: str) -> str:
                (root / "repo" / name).parent.mkdir(parents=True, exist_ok=True)
                (root / "repo" / name).write_text(name + git("rev-list", "--all"))
                git("add", "--all")
                git("-c", "user.name=Scope", "-c", "user.email=scope@example.invalid", "-c", "commit.gpgSign=false",
                    "commit", "--quiet", "-m", name)
                return git("rev-parse", "HEAD")

            def scope(event_name: str, event: dict, *given: str, proven=(), **extra) -> tuple[str, set[str]] | None:
                (root / "event.json").write_text(json.dumps(event))
                (root / "output").write_text("")
                env = {**git_environment(), "GITHUB_EVENT_NAME": event_name,
                       "GITHUB_EVENT_PATH": str(root / "event.json"), "GITHUB_OUTPUT": str(root / "output"), **extra}
                if subprocess.run(["node", str(SCRIPT), *given], cwd=root / "repo", capture_output=True, env=env).returncode:
                    return None
                outputs = dict(line.split("=", 1) for line in (root / "output").read_text().splitlines())
                selected = {job for job in JOBS if outputs[job] == "true"}
                self.assertEqual(outputs["product"], str(bool(selected - {"tooling"})).lower())
                for group, scopes in GROUPS.items():
                    runs = bool(selected & scopes) and group not in proven and not (group in MACOS and event_name == "workflow_dispatch")
                    self.assertEqual(outputs[group], str(runs).lower(), group)
                return outputs["base"], selected

            (root / "repo").mkdir()
            git("init", "--quiet", "--initial-branch=main")
            base = commit("README.md")
            git("update-ref", "refs/remotes/origin/main", base)
            cli = commit("meta-harness/meta-harness-cli/src/main.rs")
            git("mv", "meta-harness/meta-harness-cli/src/main.rs", "docs.md")
            moved = commit("docs/page.md")
            mh = {"tooling", "rust", "meta_harness"}
            self.assertEqual(scope("pull_request", {"pull_request": {"base": {"sha": cli}}}), (cli, mh))
            self.assertEqual(scope("push", {"before": cli}), (cli, mh))
            self.assertEqual(scope("push", {"before": "0" * 40}), (base, {"tooling"}))
            self.assertEqual(scope("push", {"before": "f" * 40}), (base, {"tooling"}))
            self.assertEqual(scope("workflow_dispatch", {}), ("", EVERY - {"macos_app", "installer"}))
            commit("AGENTS.md")
            self.assertEqual(scope("push", {"before": moved}), (moved, set()))
            git("update-ref", "refs/remotes/origin/main", "HEAD")
            self.assertEqual(scope("push", {"before": "f" * 40}), ("", EVERY))
            git("update-ref", "-d", "refs/remotes/origin/main")
            self.assertIsNone(scope("push", {"before": "f" * 40}))
            self.assertIsNone(scope("pull_request", {"pull_request": {}}))
            git("checkout", "--quiet", "-b", "pr", moved)
            commit("docs/pr.md")
            git("checkout", "--quiet", "main")
            tip = commit("liquid/liquid-core/src/lib.rs")
            git("-c", "user.name=Scope", "-c", "user.email=scope@example.invalid", "merge", "--quiet", "--no-ff",
                "-m", "Merge", "pr")
            self.assertEqual(scope("pull_request", {"pull_request": {"base": {"sha": moved}}}), (tip, {"tooling"}))
            self.assertEqual(scope("pull_request", {"pull_request": {"base": {"sha": moved}}}, moved)[0], moved)
            self.assertIn("rust", scope("pull_request", {}, moved)[1])

            before = git("rev-parse", "HEAD")
            push = commit("Cargo.toml")
            tree = git("rev-parse", "HEAD^{tree}")
            now = datetime.now(timezone.utc).isoformat()
            run, request = (found | {"created_at": now, "run_started_at": now, "head_commit": {"tree_id": tree}} for found in (main.RUN, main.REQUEST))

            def answer(**options) -> None:
                api = main.answers(*main.workflow_results(), on_main=[(before, "skipped"), (tip, "success")], tree=tree, run=run, request=request, **options)
                (root / "api").write_text(json.dumps({f"repos/{main.REPO}/{key}": value for key, value in api.items()}))

            pr = main.PR | {"merge_commit_sha": push, "base": {"sha": before, "ref": "main"}}
            answer(push=push, base=before, pr=pr, ancestor=before, requests=[])
            stub = root / "gh"
            stub.write_text("""#!/usr/bin/env python3
import json, sys
open('../called', 'a').write(sys.argv[1])
print(json.dumps(json.load(open('../api'))[sys.argv[2]]))
""")
            stub.chmod(0o755)
            env = dict(PATH=f"{root}:{os.environ['PATH']}", GITHUB_REF="refs/heads/main", GITHUB_SHA=push,
                       GITHUB_REPOSITORY=main.REPO, RUST_HASH="rust", NATIVE_HASH="native")

            def called() -> bool:
                found = (root / "called").exists()
                (root / "called").unlink(missing_ok=True)
                return found

            self.assertEqual(scope("push", {"before": before}, proven=GROUPS, **env), (before, EVERY - {"tooling"}))
            self.assertTrue(called())
            self.assertEqual(scope("push", {"before": base}, **env), (base, EVERY))
            for change in (dict(GITHUB_REF="refs/heads/other"), dict(GITHUB_SHA=base)):
                self.assertEqual(scope("push", {"before": before}, **(env | change)), (before, EVERY))
            env["GITHUB_SHA"] = commit("AGENTS.md")
            self.assertEqual(scope("push", {"before": push}, **env), (push, set()))
            self.assertFalse(called())

            git("checkout", "--quiet", "-b", "crate", before)
            commit("Cargo.lock")
            git("checkout", "--quiet", "main")
            tip = git("rev-parse", "HEAD")
            git("-c", "user.name=Scope", "-c", "user.email=scope@example.invalid", "merge", "--quiet", "--no-ff", "-m", "Merge", "crate")
            tree = git("rev-parse", "HEAD^{tree}")
            request["head_commit"] = {"tree_id": tree}
            answer()
            env |= dict(GITHUB_REF="refs/pull/223/merge", GITHUB_SHA=git("rev-parse", "HEAD"))

            def event(repo: str | None) -> dict:
                return {"pull_request": {"base": {"sha": before}, "head": {"repo": repo and {"full_name": repo}}}}

            own = event(main.REPO)
            self.assertEqual(scope("pull_request", own, proven=main.ON_REQUEST, **env), (tip, EVERY))
            self.assertTrue(called())
            for refused, change in ((event("fork/watershed"), {}), (event(None), {}), (own, dict(GITHUB_SHA=tip))):
                self.assertEqual(scope("pull_request", refused, **(env | change)), (tip, EVERY))
                self.assertFalse(called())
            self.assertEqual(scope("push", {"before": tip}, **(env | dict(GITHUB_REF="refs/heads/main"))), (tip, EVERY))
            self.assertFalse(called())
            self.assertEqual(scope("workflow_dispatch", {}, **env), ("", EVERY - {"macos_app", "installer"}))
            self.assertFalse(called())
            request["head_commit"] = {"tree_id": git("rev-parse", "HEAD^2^{tree}")}
            answer()
            self.assertEqual(scope("pull_request", own, **env), (tip, EVERY))
            self.assertTrue(called())
            git("checkout", "--quiet", "crate")
            own["pull_request"]["base"]["sha"] = before
            self.assertEqual(scope("pull_request", own, **(env | dict(GITHUB_SHA=git("rev-parse", "HEAD")))), (before, EVERY))
            self.assertFalse(called())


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
