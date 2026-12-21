import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";

const hosts = { "ubuntu-24.04": "Linux", "xcode-27": "macOS" };
const required = {
  tooling: ["Checks", "External links"],
  rust: Object.keys(hosts).map(os => `Tests (${os})`),
  flutter: Object.keys(hosts).map(os => `Liquid (${os})`),
  macos_app: ["Liquid macOS app (xcode-27)"],
  meta_harness: ["Meta-Harness (windows-2025)"],
  installer: ["Meta-Harness installer (xcode-27)"],
};

function single(items) {
  if (items.length !== 1) throw Error();
  return items[0];
}

function verifiedRun({ repo, base, sha, tree, scope }, get) {
  const pr = single(get(`commits/${sha}/pulls`));
  const head = pr.head.sha;
  if (!Number.isInteger(pr.number) || !pr.merged_at || pr.merge_commit_sha !== sha ||
      pr.base.sha !== base || pr.base.ref !== "main" || pr.base.repo.full_name !== repo ||
      pr.head.repo.full_name !== repo || !/^[a-f0-9]{40}$/.test(head)) return false;
  if (get(`git/commits/${head}`).tree.sha !== tree) return false;
  const diff = get(`compare/${base}...${head}?per_page=1&page=2`);
  if (diff.status !== "ahead" || diff.merge_base_commit.sha !== base) return false;

  const runs = get(`actions/workflows/ci.yml/runs?event=pull_request&head_sha=${head}`);
  const run = single(runs.workflow_runs);
  if (runs.total_count !== 1 || !Number.isInteger(run.id) || !Number.isInteger(run.run_attempt) ||
      run.path !== ".github/workflows/ci.yml" || run.event !== "pull_request" ||
      run.head_sha !== head || run.head_repository.full_name !== repo || run.head_branch !== pr.head.ref ||
      run.status !== "completed" || run.conclusion !== "success" ||
      !(pr.created_at <= run.created_at && run.updated_at <= pr.merged_at)) return false;
  const linked = single(run.pull_requests.length ? run.pull_requests : get(`commits/${head}/pulls`));
  if (linked.number !== pr.number || linked.head.sha !== head || linked.base.sha !== base) return false;

  const { jobs, total_count } = get(`actions/runs/${run.id}/attempts/${run.run_attempt}/jobs?per_page=100`);
  const names = ["Classify changes", ...Object.keys(hosts).map(os => `Gates (${os}) [pull_request]`),
    ...Object.keys(scope).flatMap(key => scope[key] ? required[key] : [])];
  if (jobs.length !== total_count || !names.every(name =>
    single(jobs.filter(job => job.name === name)).conclusion === "success")) return false;
  return run.id;
}

function missing({ scope, rust, native }, get) {
  const { actions_caches: caches, total_count } = get("actions/caches?ref=refs/heads/main&per_page=100");
  if (caches.length !== total_count || !rust || !native) return scope;
  function hit(key, path = "target") {
    const windows = key.includes("-Windows-") ? "|windows-only" : "";
    const version = createHash("sha256").update(`${path}|zstd-without-long${windows}|1.0`).digest("hex");
    return caches.some(c => c.ref === "refs/heads/main" && c.key === key && c.version === version);
  }
  const target = (job, os) => hit(`target-${job}-${os}-${rust}`);
  const pending = { tooling: false, installer: false,
    macos_app: scope.macos_app && !target("macos-app", "macOS"),
    meta_harness: scope.meta_harness && !target("windows", "Windows") };
  for (const [key, job] of [["rust", "test"], ["flutter", "liquid"]]) {
    const selected = Object.keys(hosts).filter(os => scope[key] && (!target(job, hosts[os]) ||
      (key === "flutter" && !hit(`native-v3-${hosts[os]}-${native}`, "~/.cache/zig|liquid/app/.dart_tool/hooks_runner"))));
    pending[key] = selected.length > 0;
    if (selected.length) pending[key + "_os"] = JSON.stringify(selected);
  }
  return pending;
}

export function reuse(input, get = path => JSON.parse(execFileSync("gh",
  ["api", `repos/${input.repo}/${path}`], { timeout: 15000, stdio: ["ignore", "pipe", "ignore"] }))) {
  if (input.paths.some(path => /^\.github\/workflows\/|^scripts\/(ci-main|ci-product-scope|gate)\.mjs$/.test(path))) {
    return Object.fromEntries(Object.keys(required).map(key => [key, true]));
  }
  try {
    const run = verifiedRun(input, get);
    if (run) {
      const pending = missing(input, get);
      console.error(`CI run ${run} verified tree ${input.tree}. Remaining scope: ${JSON.stringify(pending)}`);
      return pending;
    }
  } catch {
    console.error("Could not verify previous CI. Keeping all selected jobs.");
  }
  return input.scope;
}
