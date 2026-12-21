import json
import subprocess
import unittest

from test_ci_toolchain_contract import ROOT

REPO = "Open-Equilibrium/watershed"
BASE = "5db1c51e99057c0babe6bf1e9fd73e750ecc44af"
PUSH = "74b6d9f20b810965e168a11dea3610f2be402d56"
HEAD = "33d295cf331aa22d94462e3955b300c1c1ad394a"
TREE = "46b861914942b3419fef85ca7208ac3035a38c28"
PR = {"number": 223, "merge_commit_sha": PUSH, "merged_at": "2026-12-21T11:45:51Z",
      "created_at": "2026-12-21T10:25:04Z", "base": {"sha": BASE, "ref": "main", "repo": {"full_name": REPO}},
      "head": {"sha": HEAD, "ref": "liquid/github-sources", "repo": {"full_name": REPO}}}
RUN = {"id": 50789146097, "head_sha": HEAD, "head_branch": PR["head"]["ref"], "pull_requests": [],
       "event": "pull_request", "path": ".github/workflows/ci.yml", "head_repository": PR["head"]["repo"],
       "status": "completed", "conclusion": "success", "created_at": "2026-12-21T11:19:44Z",
       "updated_at": "2026-12-21T11:44:56Z", "run_attempt": 1}
NAMES = ["Classify changes", "Checks", "External links", "Tests (ubuntu-24.04)", "Tests (xcode-27)", "Liquid (ubuntu-24.04)",
         "Liquid (xcode-27)", "Liquid macOS app (xcode-27)", "Meta-Harness (windows-2025)",
         "Gates (xcode-27) [pull_request]", "Gates (ubuntu-24.04) [pull_request]"]
JOBS = [{"name": name, "conclusion": "success"} for name in NAMES]
SCOPE = dict(tooling=True, rust=True, flutter=True, macos_app=True, meta_harness=True, installer=False)
WARM = dict.fromkeys(SCOPE, False)


def cache(key):
    if key.startswith("native"):
        version = "98ab03970b2960d6f8d53d86a9228dacfddb23abc46784ac0362400b7a2eca91"
    elif "Windows" in key:
        version = "cec5eb52640caea807de448f62b54d9ce57b63b901a9a7e0c39f53de557dbc45"
    else:
        version = "92d4dc43d5e78d72ee954df584c15d89e91c7110d8b5cf7d0843aa7ffe3f665a"
    return {"ref": "refs/heads/main", "key": key, "version": version}


CACHES = [cache(f"target-{name}-rust") for name in ("test-Linux", "test-macOS", "macos-app-macOS",
                                                   "liquid-Linux", "liquid-macOS", "windows-Windows")]
CACHES += [cache(f"native-v3-{os}-zig-ghost-pub")
           for os in ("Linux", "macOS")]


class MainReuseTest(unittest.TestCase):
    def test_only_the_proven_tree_with_every_selected_job_can_skip(self):
        cases = []
        expected = []

        def case(result=SCOPE, *, paths=None, pr=PR, run=RUN, jobs=JOBS, caches=CACHES, count=1, tree=TREE, ancestor=BASE, error=False):
            cases.append({"paths": paths or ["meta-harness/meta-harness-core/src/lib.rs"], "error": error, "api": {
                f"commits/{PUSH}/pulls": [pr], f"commits/{HEAD}/pulls": [pr],
                f"git/commits/{HEAD}": {"tree": {"sha": tree}},
                f"compare/{BASE}...{HEAD}?per_page=1&page=2": {"status": "ahead", "merge_base_commit": {"sha": ancestor}},
                f"actions/workflows/ci.yml/runs?event=pull_request&head_sha={HEAD}": {"total_count": count, "workflow_runs": [run] * count},
                "actions/runs/50789146097/attempts/1/jobs?per_page=100": {"total_count": len(jobs), "jobs": jobs},
                "actions/caches?ref=refs/heads/main&per_page=100": {"total_count": len(caches), "actions_caches": caches},
            }})
            expected.append(result)

        case(WARM)
        case(WARM, run=RUN | {"pull_requests": [PR]})
        case(tree=BASE)
        case(ancestor=HEAD)
        case(pr=PR | {"merge_commit_sha": BASE})
        case(pr=PR | {"base": PR["base"] | {"ref": "other"}})
        case(pr=PR | {"head": PR["head"] | {"repo": {"full_name": "fork/repo"}}})
        case(count=0)
        case(count=2)
        case(error=True)
        for path in (".github/workflows/other.yml", ".github/workflows/README.md", "scripts/ci-main.mjs", "scripts/ci-product-scope.mjs", "scripts/gate.mjs"):
            case(dict.fromkeys(SCOPE, True), paths=[path])
        for change in (dict(conclusion="failure"), dict(event="workflow_dispatch"), dict(path="other.yml"),
                       dict(head_repository={"full_name": "fork/repo"}), dict(head_sha=BASE), dict(pull_requests=[{"number": 1}])):
            case(run=RUN | change)
        for name in NAMES:
            case(jobs=[job if job["name"] != name else job | {"conclusion": "skipped"} for job in JOBS])
        case(jobs=JOBS + JOBS[:1])
        for change in (dict(ref="refs/pull/223/merge"), dict(version="stale"), dict(key="prefix")):
            case(WARM | {"rust": True, "rust_os": '["ubuntu-24.04"]'}, caches=[CACHES[0] | change, *CACHES[1:]])
        case(WARM | {"flutter": True, "flutter_os": '["xcode-27"]'}, caches=CACHES[:-1])
        case(WARM | {"meta_harness": True, "macos_app": True}, caches=[*CACHES[:2], *CACHES[3:5], *CACHES[6:]])
        program = """
          import { reuse } from './scripts/ci-main.mjs';
          import { readFileSync } from 'node:fs';
          const { input, cases } = JSON.parse(readFileSync(0));
          console.log(JSON.stringify(cases.map(({paths, error, api}) => reuse({...input, paths}, path => {
            if (error) throw Error();
            return api[path];
          }))));
        """
        data = {"input": dict(repo=REPO, base=BASE, sha=PUSH, tree=TREE, scope=SCOPE, rust="rust", native="zig-ghost-pub"), "cases": cases}
        actual = subprocess.check_output(["node", "--input-type=module", "-e", program], cwd=ROOT, text=True, input=json.dumps(data),
                                         stderr=subprocess.PIPE)
        results = json.loads(actual)
        self.assertEqual(len(results), len(expected))
        for index, result in enumerate(results):
            with self.subTest(case=index):
                self.assertEqual(result, expected[index])
