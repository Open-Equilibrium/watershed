import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";

const DAY = 24 * 60 * 60 * 1000;
const CHECKS = /^\.github\/workflows\/|^scripts\/(ci-main|ci-product-scope|gate)\.mjs$/;
const ONLY_RELEASED = /^liquid\/app\/(hook|macos\/Runner(\.xcodeproj|\/Configs))\/|^liquid\/app\/macos\/Runner\/[^/]+\.(entitlements|plist)$|^scripts\/build-macos-app-worker\.sh$/;
const shards = (name, total) => Array.from({ length: total }, (_, i) => `${name} (ubuntu-24.04, ${i + 1}/${total})`);
const GROUPS = {
  tooling: { scopes: ["tooling"], jobs: ["Checks"], caches: ["target-v2-checks-Linux"] },
  linux_rust: { scopes: ["rust"], jobs: [...shards("Tests", 3), "Rust coverage"], caches: ["target-v2-test-Linux"] },
  linux_flutter: { scopes: ["flutter"], jobs: [...shards("Liquid", 4), "Liquid coverage", "Liquid checks"],
    caches: ["target-v2-liquid-Linux", "target-v2-liquid-checks-Linux", "native-v3-Linux"] },
  windows: { scopes: ["meta_harness"], jobs: ["Meta-Harness (windows-2025)"], caches: ["target-v2-windows-Windows"] },
  macos_rust: { scopes: ["rust", "installer"], jobs: ["Tests (xcode-27)"], caches: ["target-v2-macos-rust-macOS"] },
  macos_liquid: { scopes: ["flutter", "macos_app"], jobs: ["Liquid (xcode-27)"],
    caches: ["target-v2-macos-liquid-macOS", "native-v3-macOS"] },
};
const ON_REQUEST = ["linux_rust", "linux_flutter", "windows"];

export const groups = scope => Object.fromEntries(
  Object.entries(GROUPS).map(([name, group]) => [name, group.scopes.some(key => scope[key])]));

function only(items, label) {
  if (items.length !== 1) throw Error(`expected one ${label}, found ${items.length}`);
  return items[0];
}

function complete(page, key) {
  if (page[key].length !== page.total_count) throw Error(`incomplete ${key} list`);
  return page[key];
}

function hit(caches, key) {
  const paths = key.startsWith("native-") ? "~/.cache/zig|liquid/app/.dart_tool/hooks_runner" : "target";
  const windows = key.includes("-Windows-") ? "|windows-only" : "";
  const version = createHash("sha256").update(`${paths}|zstd-without-long${windows}|1.0`).digest("hex");
  return caches.some(c => c.ref === "refs/heads/main" && c.key === key && c.version === version);
}

function ended(run, get) {
  const jobs = complete(get(`actions/runs/${run.id}/attempts/${run.run_attempt}/jobs?per_page=100`), "jobs");
  return name => {
    const found = jobs.filter(job => job.name === name);
    return found.length === 1 ? found[0].conclusion : null;
  };
}

function passed(run, { repo, now, event }, get) {
  const age = now - Date.parse(run.created_at);
  if (run.path !== ".github/workflows/ci.yml" || run.event !== event || run.repository.full_name !== repo ||
      run.head_repository.full_name !== repo) throw Error("different CI source");
  if (run.status !== "completed") throw Error(`run ${run.id} has not finished`);
  if (!(age >= 0 && age <= DAY)) throw Error(`run ${run.id} is older than 24 hours`);
  const result = ended(run, get);
  const green = name => result(name) === "success";
  return green("Classify changes") ? Object.keys(GROUPS).filter(name => GROUPS[name].jobs.every(green)) : [];
}

function requested(input, get) {
  const runs = get("actions/workflows/ci.yml/runs?event=workflow_dispatch&per_page=100").workflow_runs
    .filter(run => run.head_commit?.tree_id === input.tree)
    .toSorted((a, b) => Date.parse(b.run_started_at) - Date.parse(a.run_started_at));
  if (!runs.length) throw Error("no run on request had this tree");
  if (get(`git/commits/${runs[0].head_sha}`).tree.sha !== input.tree) throw Error("different tree");
  const proven = passed(runs[0], { ...input, event: "workflow_dispatch" }, get).filter(name => ON_REQUEST.includes(name));
  return { id: runs[0].id, proven };
}

function merged({ base, sha, ...input }, get) {
  const pr = only(get(`commits/${sha}/pulls`), "pull request");
  const head = pr.head.sha;
  if (pr.merge_commit_sha !== sha || pr.base.ref !== "main" || pr.base.sha !== base ||
      pr.head.repo.full_name !== input.repo) throw Error("not a local squash onto this main parent");
  if (get(`git/commits/${head}`).tree.sha !== input.tree) throw Error("different tree");
  if (get(`compare/${base}...${head}?per_page=1&page=2`).merge_base_commit.sha !== base) throw Error("base moved");
  const run = only(complete(get(`actions/workflows/ci.yml/runs?event=pull_request&head_sha=${head}`), "workflow_runs"), "CI run");
  if (run.head_sha !== head || run.head_branch !== pr.head.ref ||
      run.pull_requests.some(p => p.number !== pr.number)) throw Error("different CI source");
  return { id: run.id, proven: passed(run, { ...input, event: "pull_request" }, get) };
}

function requireProvenBase({ history }, get) {
  const runs = get("actions/workflows/ci.yml/runs?event=push&branch=main&per_page=100").workflow_runs;
  for (const sha of history) {
    const run = only(runs.filter(found => found.head_sha === sha), `run of main at ${sha}`);
    const result = ended(run, get);
    const mac = result("Classify changes") === "success" ? result(GROUPS.macos_rust.jobs[0]) : null;
    if (mac === "success") return;
    if (mac !== "skipped") throw Error(`main run ${run.id} does not prove macOS Rust`);
  }
  throw Error("no main run in reach ran macOS Rust");
}

export function reuse({ event, paths, selected, rust, native, now = Date.now(), ...input }, get = path => JSON.parse(execFileSync("gh",
  ["api", `repos/${input.repo}/${path}`], { timeout: 15000, maxBuffer: 2 ** 26, stdio: ["ignore", "pipe", "inherit"] }))) {
  const push = event === "push";
  if (paths.some(path => CHECKS.test(path))) {
    console.error("Running all jobs because a workflow or selector changed");
    return push ? groups({ tooling: true, rust: true, flutter: true, meta_harness: true }) : selected;
  }
  const proven = new Set();
  for (const source of push ? [merged, requested] : [requested]) {
    try {
      const found = source({ ...input, now }, get);
      for (const name of found.proven) proven.add(name);
      console.error(`Run ${found.id} proves for tree ${input.tree}: ${found.proven.join(", ") || "nothing"}`);
    } catch (error) {
      console.error(`Not reused: ${error.message}`);
    }
  }
  if (push && proven.has("macos_rust")) {
    try {
      requireProvenBase(input, get);
    } catch (error) {
      proven.delete("macos_rust");
      console.error(`Running macos_rust in full: ${error.message}`);
    }
  }
  if (push && paths.some(path => ONLY_RELEASED.test(path)) && proven.delete("macos_liquid")) {
    console.error("Running macos_liquid: a pull request does not build the released app");
  }
  const pending = { ...selected };
  try {
    const saved = push && proven.size ? complete(get("actions/caches?ref=refs/heads/main&per_page=100"), "actions_caches") : [];
    for (const name of proven) {
      const missing = push && (name !== "tooling" || selected.linux_rust) && GROUPS[name].caches.some(key => !hit(saved, `${key}-${key.startsWith("native-") ? native : rust}`));
      if (missing) console.error(`Running ${name} to write its cache`);
      else pending[name] = false;
    }
  } catch (error) {
    console.error(`Keeping all selected jobs: ${error.message}`);
    return selected;
  }
  return pending;
}
