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
NOW = "2026-12-20T12:00:00Z"
RUN = {"id": 50789146097, "head_sha": HEAD, "head_branch": PR["head"]["ref"], "pull_requests": [],
       "event": "pull_request", "path": ".github/workflows/ci.yml", "head_repository": PR["head"]["repo"],
       "repository": {"full_name": REPO}, "status": "completed", "conclusion": "success", "run_attempt": 1,
       "created_at": "2026-12-20T10:00:00Z", "run_started_at": "2026-12-20T10:00:00Z", "head_commit": {"tree_id": TREE}}
CHECK = "1c3f0a5e7d9b2468ace013579bdf02468ace1357"
REQUEST = RUN | {"id": 50789146000, "head_sha": CHECK, "head_branch": "check/33d295cf331a", "event": "workflow_dispatch"}
JOBS_OF = {"tooling": ["checks"], "linux_rust": ["test", "test-coverage"], "linux_flutter": ["liquid", "liquid-coverage", "liquid-checks"],
           "macos_rust": ["macos-rust"], "macos_liquid": ["macos-liquid"], "windows": ["windows"]}
ALL = dict.fromkeys(JOBS_OF, True)
NONE = dict.fromkeys(ALL, False)
ON_REQUEST = ("linux_rust", "linux_flutter", "windows")
OLD = "2026-12-19T11:59:59Z"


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
        for kind, suffix in (("Rust build", "rust"), ("native builds", "native")):
            if f"Save {kind}" not in steps[job]:
                continue
            restore = steps[job][f"Restore {kind}"]
            key = field(restore, "key").replace("${{ github.job }}", job).replace("${{ runner.os }}", os)
            key = key.replace("${{ needs.scope.outputs.rust_key }}" if suffix == "rust" else field(scope, "NATIVE_HASH"), suffix)
            paths = field(restore, "path") if suffix == "rust" else "|".join(
                line.strip() for line in restore if line.startswith("            "))
            windows = "|windows-only" if os == "Windows" else ""
            version = hashlib.sha256(f"{paths}|zstd-without-long{windows}|1.0".encode()).hexdigest()
            caches.append({"ref": "refs/heads/main", "key": key, "version": version})
    return ran, caches


def names(group):
    workflow = workflow_text()
    return [field(jobs(workflow)[job], "name").split(" (")[0] for job in JOBS_OF[group]]


def answers(ran, caches, *, push=PUSH, base=BASE, pr=PR, run=RUN, request=REQUEST, requests=None, asked=None, tree=TREE, asked_tree=None,
            ancestor=BASE, count=1, job_delta=0, cache_delta=0, run_delta=0, on_main=((BASE, "success"),)):
    on_request = [job if "xcode" not in job["name"] else job | {"conclusion": "skipped"} for job in ran] if asked is None else asked
    jobs_of = "actions/runs/{id}/attempts/{run_attempt}/jobs?per_page=100".format_map
    before = [{"id": number, "head_sha": sha, "run_attempt": 1} for number, (sha, *_) in enumerate(on_main)]
    listed = [[{"name": "Tests (xcode-27)", "conclusion": mac}, {"name": "Classify changes", "conclusion": (*scope, "success")[0]}] for _, mac, *scope in on_main]
    return {
        "actions/workflows/ci.yml/runs?event=push&branch=main&per_page=100": {"total_count": 345, "workflow_runs": before},
        **{jobs_of(run): {"total_count": len(jobs), "jobs": jobs} for run, jobs in zip(before, listed)},
        f"commits/{push}/pulls": [pr],
        f"git/commits/{HEAD}": {"tree": {"sha": tree}},
        f"git/commits/{CHECK}": {"tree": {"sha": asked_tree or request["head_commit"]["tree_id"]}},
        f"compare/{base}...{HEAD}?per_page=1&page=2": {"merge_base_commit": {"sha": ancestor}},
        f"actions/workflows/ci.yml/runs?event=pull_request&head_sha={HEAD}": {"total_count": count + run_delta, "workflow_runs": [run] * count},
        "actions/workflows/ci.yml/runs?event=workflow_dispatch&per_page=100": {"total_count": 611, "workflow_runs": [request] if requests is None else requests},
        jobs_of(run): {"total_count": len(ran) + job_delta, "jobs": ran},
        jobs_of(request): {"total_count": len(on_request) + job_delta, "jobs": on_request},
        "actions/caches?ref=refs/heads/main&per_page=100": {"total_count": len(caches) + cache_delta, "actions_caches": caches},
    }


def reused(cases, **given):
    program = """
      import { reuse } from './scripts/ci-main.mjs';
      import { readFileSync } from 'node:fs';
      const { input, cases } = JSON.parse(readFileSync(0));
      console.log(JSON.stringify(cases.map(([changes, api]) => reuse({...input, ...changes, now: Date.parse(input.now)}, path => {
        if (!(path in api)) throw Error('API error');
        return api[path];
      }))));
    """
    data = {"input": dict(repo=REPO, base=BASE, sha=PUSH, tree=TREE, history=[BASE], selected=ALL, paths=[], rust="rust", native="native", now=NOW) | given,
            "cases": cases}
    return json.loads(subprocess.run(["node", "--input-type=module", "-e", program], cwd=ROOT, text=True, input=json.dumps(data),
                                     capture_output=True, check=True).stdout)


WORKFLOWS = (".github/workflows/ci.yml", ".github/workflows/other.yml", "scripts/ci-main.mjs", "scripts/ci-product-scope.mjs", "scripts/gate.mjs")


class RequestedRunTest(unittest.TestCase):
    def check(self, cases):
        results = reused([[changes, api] for _, _, changes, api in cases], event="pull_request")
        for (label, want, _, _), result in zip(cases, results, strict=True):
            with self.subTest(label):
                self.assertEqual(result, want)

    def test_a_pull_request_skips_only_the_linux_and_windows_groups_that_passed_on_its_tree(self):
        ran, caches = workflow_results()
        left = ALL | dict.fromkeys(ON_REQUEST, False)
        cases = [("all green", left, {}, answers(ran, caches)),
                 ("macOS and Checks run even if a run on request had them", left, {}, answers(ran, caches, asked=ran)),
                 ("a group the change does not need stays out", left | {"macos_liquid": False}, {"selected": ALL | {"windows": False, "macos_liquid": False}},
                  answers(ran, caches)),
                 ("another group's red job", left, {}, answers(ran, caches, request=REQUEST | {"conclusion": "failure"})),
                 ("no cache list is needed", left, {}, answers(ran, [], cache_delta=1)),
                 ("a second attempt that passed", left, {}, answers(ran, caches, request=REQUEST | {"run_attempt": 2, "run_started_at": "2026-12-20T11:00:00Z"})),
                 ("exactly 24 hours", left, {}, answers(ran, caches, request=REQUEST | {"created_at": "2026-12-19T12:00:00Z"}))]
        for group in ON_REQUEST:
            for job in ran:
                if job["name"].split(" (")[0] not in names(group) or "xcode" in job["name"]:
                    continue
                for label, asked in (("missing", [j for j in ran if j != job]), ("twice", ran + [job]),
                                     *((c, [j | {"conclusion": c} if j == job else j for j in ran]) for c in ("skipped", "failure", "cancelled", None))):
                    cases.append((f"{job['name']} {label}", left | {group: True}, {}, answers(ran, caches, asked=asked)))
        self.check(cases)

    def test_a_pull_request_runs_everything_in_doubt(self):
        ran, caches = workflow_results()
        red = [job | {"conclusion": "failure"} for job in ran]
        newer = REQUEST | {"run_attempt": 2, "run_started_at": "2026-12-20T11:00:00Z"}
        cases = [(f"it edits {path}", ALL, {"paths": [path]}, answers(ran, caches)) for path in WORKFLOWS]
        for label, change in (("another workflow file", {"path": ".github/workflows/other.yml"}), ("another event", {"event": "pull_request"}),
                              ("a push", {"event": "push"}), ("a fork", {"head_repository": {"full_name": "fork/watershed"}}),
                              ("another repository", {"repository": {"full_name": "other/watershed"}}),
                              ("older than 24 hours", {"created_at": OLD}), ("rerun of an old run", {"created_at": OLD, "run_attempt": 2}),
                              ("a time in the future", {"created_at": "2026-12-20T12:00:01Z"}), ("no time", {"created_at": None}),
                              ("still running", {"status": "in_progress", "conclusion": None}),
                              ("another tree", {"head_commit": {"tree_id": BASE}}), ("no commit", {"head_commit": None})):
            cases.append((label, ALL, {}, answers(ran, caches, request=REQUEST | change, asked_tree=TREE)))
        cases += [("a listed tree that the commit does not have", ALL, {}, answers(ran, caches, asked_tree=BASE)),
                  ("no run", ALL, {}, answers(ran, caches, requests=[])),
                  ("an incomplete list of jobs", ALL, {}, answers(ran, caches, job_delta=1)),
                  ("no classification", ALL, {}, answers(ran, caches, asked=[job for job in ran if job["name"] != "Classify changes"])),
                  ("no API", ALL, {}, {})]
        later = answers(ran, caches, request=newer, asked=red, requests=[REQUEST, newer])
        first = answers(ran, caches)
        cases.append(("a later attempt that failed", ALL, {}, first | later))
        other = REQUEST | {"id": 1, "run_started_at": "2026-12-20T11:30:00Z", "created_at": "2026-12-20T09:00:00Z"}
        cases.append(("another run whose last attempt began later and failed", ALL, {},
                      first | answers(ran, caches, request=other, asked=red, requests=[REQUEST, other])))
        self.check(cases)


class MainReuseTest(unittest.TestCase):
    def test_main_skips_only_what_passed_on_its_tree_and_has_its_caches(self):
        ran, caches = workflow_results()
        no_request = {"requests": []}
        cases = []
        expected = []

        def case(result=ALL, *, changes=None, **options):
            cases.append([changes or {}, answers(**({"ran": ran, "caches": caches} | no_request | options))])
            expected.append(result)

        case(NONE)
        case(NONE, run=RUN | {"run_attempt": 2, "pull_requests": [PR]}, ran=ran + [{"name": "External links", "conclusion": "failure"}])
        case(NONE, run=RUN | {"conclusion": "failure"})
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
        for path in (*WORKFLOWS, ".github/workflows/README.md"):
            case(changes={"paths": [path], "selected": NONE | {"tooling": True}})
        for path in ("liquid/app/hook/build.dart", "liquid/app/macos/Runner/Release.entitlements", "liquid/app/macos/Runner.xcodeproj/project.pbxproj",
                     "scripts/build-macos-app-worker.sh"):
            case(NONE | {"macos_liquid": True}, changes={"paths": [path]})
        case(NONE, changes={"paths": ["liquid/app/macos/RunnerTests/start.sh", "liquid/app/lib/main.dart"]})
        for change in (dict(event="workflow_dispatch"), dict(path="other.yml"), dict(head_sha=BASE), dict(pull_requests=[{"number": 1}]),
                       dict(head_repository={"full_name": "fork/repo"}), dict(repository={"full_name": "other/repo"}),
                       dict(created_at=OLD), dict(status="in_progress")):
            case(run=RUN | change)
        for group in JOBS_OF:
            for job in ran:
                if job["name"].split(" (")[0] in names(group) and ("xcode" in job["name"]) == group.startswith("macos"):
                    case(NONE | {group: True}, ran=[item if item != job else job | {"conclusion": "skipped"} for item in ran])
        case(ran=[job for job in ran if job["name"] != "Classify changes"])
        for cache in caches:
            key = cache["key"]
            group = ("tooling" if key.startswith("target-v2-checks-") else "windows" if "windows" in key else "linux_rust" if key.startswith("target-v2-test-") else
                     "macos_rust" if key.startswith("target-v2-macos-rust-") else "macos_liquid" if "macOS" in key else "linux_flutter")
            case(NONE | {group: True}, caches=[c for c in caches if c != cache])
        for change in (dict(ref="refs/pull/223/merge"), dict(version="stale"), dict(key="prefix")):
            case(NONE | {"macos_rust": True}, caches=[c | change if c["key"].startswith("target-v2-macos-rust-") else c for c in caches])
        case(NONE, changes={"selected": NONE | {"tooling": True}}, caches=[])
        no_mac = [job if "xcode-27)" not in job["name"] else job | {"conclusion": "cancelled"} for job in ran]
        case(NONE | {"macos_rust": True, "macos_liquid": True}, ran=no_mac, run=RUN | {"conclusion": "failure"})
        case(NONE | dict.fromkeys(("tooling", "macos_rust", "macos_liquid"), True), count=0, requests=None, asked=ran)
        reused_there = [job if "ubuntu-24.04, " not in job["name"] else job | {"conclusion": "skipped"} for job in ran]
        case(NONE, ran=reused_there, requests=None, asked=ran)
        case(NONE | {"linux_rust": True, "linux_flutter": True}, ran=reused_there)
        full, line = NONE | {"macos_rust": True}, {"history": [BASE, HEAD, CHECK]}
        for want, *on_main in (
            (NONE, (BASE, "success"), (HEAD, "cancelled")),
            (NONE, (BASE, "skipped"), (HEAD, "skipped"), (CHECK, "success")),
            (full, (BASE, "cancelled"), (HEAD, "success")),
            (full, (BASE, "skipped"), (HEAD, "failure"), (CHECK, "success")),
            (full, (BASE, None), (HEAD, "success")),
            (full, (BASE, "skipped"), (CHECK, "success")),
            (full, (BASE, "skipped"), (BASE, "skipped"), (HEAD, "success")),
            (full, (BASE, "skipped", "failure"), (HEAD, "success")),
            (full, (BASE, "skipped"), (HEAD, "skipped"), (CHECK, "skipped")),
            (full, (PUSH, "success"))):
            case(want, changes=line, on_main=on_main)
        cases.append([{}, {}])
        expected.append(ALL)
        for i, (result, want) in enumerate(zip(reused(cases, event="push"), expected, strict=True)):
            with self.subTest(case=i):
                self.assertEqual(result, want)
