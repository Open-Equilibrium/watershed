import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";

const os = ["ubuntu-24.04", "xcode-27"];
const shards = (name, total) => Array.from({ length: total }, (_, i) => `${name} (ubuntu-24.04, ${i + 1}/${total})`);
const jobs = {
  tooling: ["Checks"], rust: [...shards("Tests", 3), "Rust coverage", "Tests (xcode-27)"],
  flutter: [...shards("Liquid", 4), "Liquid coverage", "Liquid checks", "Liquid (xcode-27)"],
  macos_app: ["Liquid (xcode-27)"], meta_harness: ["Meta-Harness (windows-2025)"], installer: ["Tests (xcode-27)"],
};

function only(items, label) {
  if (items.length !== 1) throw Error(`expected one ${label}, found ${items.length}`);
  return items[0];
}

function complete(page, key) {
  if (page[key].length !== page.total_count) throw Error(`incomplete ${key} list`);
  return page[key];
}

function hit(caches, key) {
  const paths = { native: "~/.cache/zig|liquid/app/.dart_tool/hooks_runner", llama: "liquid/liquid-model-runtime/engine",
    target: "target" }[key.split("-")[0]];
  const windows = key.includes("-Windows-") ? "|windows-only" : "";
  const version = createHash("sha256").update(`${paths}|zstd-without-long${windows}|1.0`).digest("hex");
  return caches.some(c => c.ref === "refs/heads/main" && c.key === key && c.version === version);
}

export function reuse({ repo, base, sha, tree, paths, scope, rust, native, llama }, get = path => JSON.parse(execFileSync("gh",
  ["api", `repos/${repo}/${path}`], { timeout: 15000, stdio: ["ignore", "pipe", "inherit"] }))) {
  if (paths.some(path => /^\.github\/workflows\/|^scripts\/(ci-main|ci-product-scope|gate)\.mjs$/.test(path))) {
    console.error("Running all jobs because a workflow or selector changed");
    return Object.fromEntries(Object.keys(jobs).map(key => [key, true]));
  }
  try {
    const pr = only(get(`commits/${sha}/pulls`), "pull request");
    const head = pr.head.sha;
    if (pr.merge_commit_sha !== sha || pr.base.ref !== "main" || pr.base.sha !== base ||
        pr.head.repo.full_name !== repo) throw Error("not a local squash onto this main parent");
    if (get(`git/commits/${head}`).tree.sha !== tree) throw Error("different tree");
    if (get(`compare/${base}...${head}?per_page=1&page=2`).merge_base_commit.sha !== base) throw Error("base moved");
    const runs = get(`actions/workflows/ci.yml/runs?event=pull_request&head_sha=${head}`);
    const run = only(complete(runs, "workflow_runs"), "CI run");
    if (run.path !== ".github/workflows/ci.yml" || run.event !== "pull_request" || run.head_sha !== head ||
        run.head_repository.full_name !== repo || run.head_branch !== pr.head.ref ||
        run.pull_requests.some(p => p.number !== pr.number)) throw Error("different CI source");
    if (run.conclusion !== "success") throw Error(`run ${run.id} did not pass`);
    const ran = complete(get(`actions/runs/${run.id}/attempts/${run.run_attempt}/jobs?per_page=100`), "jobs");
    const selected = Object.keys(jobs).filter(key => scope[key]);
    const gates = os.map(o => `Gates (${o}) [pull_request]`);
    for (const name of ["Classify changes", ...gates, ...selected.flatMap(key => jobs[key])]) {
      if (only(ran.filter(j => j.name === name), name).conclusion !== "success") throw Error(`${name} did not pass`);
    }
    const saved = complete(get("actions/caches?ref=refs/heads/main&per_page=100"), "actions_caches");
    const keys = {
      tooling: [], installer: [], macos_app: [`target-v2-macos-liquid-macOS-${rust}`, `native-v3-macOS-${native}`, `llama-v1-macOS-${llama}`],
      meta_harness: [`target-v2-windows-Windows-${rust}`],
      rust: [`target-v2-test-Linux-${rust}`, `target-v2-macos-rust-macOS-${rust}`],
      flutter: [`target-v2-liquid-Linux-${rust}`, `target-v2-liquid-checks-Linux-${rust}`, `native-v3-Linux-${native}`,
        `target-v2-macos-liquid-macOS-${rust}`, `native-v3-macOS-${native}`],
    };
    const pending = { ...scope };
    for (const key of selected) pending[key] = keys[key].some(k => !hit(saved, k));
    console.error(`Run ${run.id} passed tree ${tree}. Missing caches for: ${selected.filter(k => pending[k]).join(", ") || "none"}`);
    return pending;
  } catch (error) {
    console.error(`Keeping all selected jobs: ${error.message}`);
    return scope;
  }
}
