import hashlib
import json
import subprocess
import unittest

from test_ci_toolchain_contract import ROOT, all_steps, field, jobs, workflow_text

REPO = "Open-Equilibrium/watershed"
BASE = "5db1c51e99057c0babe6bf1e9fd73e750ecc44af"
PUSH = "74b6d9f20b810965e168a11dea3610f2be402d56"
HEAD = "33d295cf331aa22d94462e3955b300c1c1ad394a"
TREE = "46b861914942b3419fef85ca7208ac3035a38c28"
PR = {"number": 223, "merge_commit_sha": PUSH, "base": {"sha": BASE, "ref": "main"},
      "head": {"sha": HEAD, "ref": "liquid/github-sources", "repo": {"full_name": REPO}}}
RUN = {"id": 50789146097, "head_sha": HEAD, "head_branch": PR["head"]["ref"], "pull_requests": [],
       "event": "pull_request", "path": ".github/workflows/ci.yml", "head_repository": PR["head"]["repo"],
       "conclusion": "success", "run_attempt": 1}
ALL = dict(tooling=True, rust=True, flutter=True, macos_app=True, meta_harness=True, installer=True)
RUST_CACHES = ("target-v2-test-", "target-v2-macos-rust-")
WARM = dict.fromkeys(ALL, False)


def workflow_results():
    workflow = workflow_text()
    steps = all_steps(workflow)
    scope = steps["scope"]["Classify changes"]
    ran, caches = [], []
    for job, lines in jobs(workflow).items():
        if job in ("links", "runtime"):
            continue
        dimension = "os" if field(lines, "os") else "shard"
        values = (field(lines, dimension) or "").strip("[]").split(", ")
        for value in values:
            name = field(lines, "name").replace(f"${{{{ matrix.{dimension} }}}}", value)
            name = name.replace("${{ strategy.job-total }}", str(len(values))).replace("${{ github.event_name }}", "pull_request")
            ran.append({"name": name, "conclusion": "success"})
        os = {"ubuntu-24.04": "Linux", "xcode-27": "macOS", "windows-2025": "Windows"}[field(lines, "runs-on")]
        for kind, suffix in (("Rust build", "rust"), ("native builds", "native"), ("llama.cpp build", "llama")):
            if f"Save {kind}" not in steps[job]:
                continue
            restore = steps[job][f"Restore {kind}"]
            key = field(restore, "key").replace("${{ github.job }}", job).replace("${{ runner.os }}", os)
            key = key.replace(field(scope, suffix.upper() + "_HASH"), suffix)
            paths = field(restore, "path") if suffix != "native" else "|".join(
                line.strip() for line in restore if line.startswith("            "))
            windows = "|windows-only" if os == "Windows" else ""
            version = hashlib.sha256(f"{paths}|zstd-without-long{windows}|1.0".encode()).hexdigest()
            caches.append({"ref": "refs/heads/main", "key": key, "version": version})
    return ran, caches


def answers(ran, caches, *, push=PUSH, base=BASE, pr=PR, run=RUN, tree=TREE, ancestor=BASE,
            count=1, job_delta=0, cache_delta=0, run_delta=0):
    return {
        f"commits/{push}/pulls": [pr],
        f"git/commits/{HEAD}": {"tree": {"sha": tree}},
        f"compare/{base}...{HEAD}?per_page=1&page=2": {"merge_base_commit": {"sha": ancestor}},
        f"actions/workflows/ci.yml/runs?event=pull_request&head_sha={HEAD}": {"total_count": count + run_delta, "workflow_runs": [run] * count},
        f"actions/runs/{run['id']}/attempts/{run['run_attempt']}/jobs?per_page=100": {"total_count": len(ran) + job_delta, "jobs": ran},
        "actions/caches?ref=refs/heads/main&per_page=100": {"total_count": len(caches) + cache_delta, "actions_caches": caches},
    }


class MainReuseTest(unittest.TestCase):
    def test_only_the_proven_tree_with_workflow_jobs_and_matching_caches_can_skip(self):
        ran, caches = workflow_results()
        cases = []
        expected = []

        def case(result=ALL, *, changes=None, **options):
            cases.append([changes or {}, answers(**({"ran": ran, "caches": caches} | options))])
            expected.append(result)

        case(WARM)
        case(WARM, run=RUN | {"run_attempt": 2, "pull_requests": [PR]}, ran=ran + [{"name": "External links", "conclusion": "failure"}])
        case(tree=BASE)
        case(ancestor=HEAD)
        case(pr=PR | {"merge_commit_sha": BASE})
        case(pr=PR | {"head": PR["head"] | {"repo": {"full_name": "fork/repo"}}})
        case(pr=PR | {"base": {"ref": "other", "sha": BASE}})
        case(pr=PR | {"base": {"ref": "main", "sha": HEAD}})
        case(run=RUN | {"head_branch": "other"})
        case(run_delta=1)
        case(count=0)
        case(count=2)
        case(job_delta=1)
        case(cache_delta=1)
        for path in (".github/workflows/other.yml", ".github/workflows/README.md", "scripts/ci-main.mjs", "scripts/ci-product-scope.mjs", "scripts/gate.mjs"):
            case(changes={"paths": [path], "scope": WARM | {"tooling": True}})
        for change in (dict(conclusion="failure"), dict(event="workflow_dispatch"), dict(path="other.yml"),
                       dict(head_sha=BASE), dict(pull_requests=[{"number": 1}]), dict(head_repository={"full_name": "fork/repo"})):
            case(run=RUN | change)
        for job in ran:
            case(ran=[item if item != job else job | {"conclusion": "skipped"} for item in ran])
        case(ran=ran + ran[:1])
        for cache in caches:
            key = cache["key"]
            groups = (["rust"] if key.startswith(RUST_CACHES) else ["meta_harness"] if "windows" in key else
                      ["macos_app"] if key.startswith("llama-") else ["flutter", "macos_app"] if "macOS" in key else ["flutter"])
            case(WARM | dict.fromkeys(groups, True), caches=[c for c in caches if c != cache])
        for change in (dict(ref="refs/pull/223/merge"), dict(version="stale"), dict(key="prefix")):
            case(WARM | {"rust": True}, caches=[c | change if c["key"].startswith(RUST_CACHES) else c for c in caches])
        case(WARM, changes={"scope": WARM | {"tooling": True}}, caches=[])
        cases.append([{}, {}])
        expected.append(ALL)
        program = """
          import { reuse } from './scripts/ci-main.mjs';
          import { readFileSync } from 'node:fs';
          const { input, cases } = JSON.parse(readFileSync(0));
          console.log(JSON.stringify(cases.map(([changes, api]) => reuse({...input, ...changes}, path => {
            if (!(path in api)) throw Error('API error');
            return api[path];
          }))));
        """
        data = {"input": dict(repo=REPO, base=BASE, sha=PUSH, tree=TREE, scope=ALL, paths=[], rust="rust", native="native", llama="llama"), "cases": cases}
        actual = subprocess.run(["node", "--input-type=module", "-e", program], cwd=ROOT, text=True, input=json.dumps(data),
                                capture_output=True, check=True)
        self.assertIn("API error", actual.stderr)
        results = json.loads(actual.stdout)
        for i, (result, want) in enumerate(zip(results, expected, strict=True)):
            with self.subTest(case=i):
                self.assertEqual(result, want)
