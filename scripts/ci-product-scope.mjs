import { spawnSync } from "node:child_process";
import { appendFileSync, readFileSync } from "node:fs";

const JOBS = ["rust", "meta_harness", "flutter", "macos_app", "installer"];
const LIQUID = ["rust", "flutter", "macos_app"];
const RULES = [
  [/^(AGENTS\.md$|\.agents\/|\.codex\/)/, null],
  [/^liquid\/app\/(test|integration_test|test_driver)\//, ["flutter"]],
  [/^liquid\/app\/macos\//, ["macos_app"]],
  [/^liquid\/app\//, ["flutter", "macos_app"]],
  [/^liquid\/liquid-cli\/(?!skills\/)/, ["rust", "macos_app", "meta_harness"]],
  [/^liquid\/liquid-(app-runtime|channel)\//, [...LIQUID, "meta_harness"]],
  [/^liquid\/liquid-[\w-]+\//, LIQUID],
  [/^meta-harness\/meta-harness-(cli|launcher)\//, ["rust", "meta_harness"]],
  [/^(meta-harness\/meta-harness-core|shared\/[\w-]+)\//, [...LIQUID, "meta_harness"]],
  [/^meta-harness\/t3\.lock$/, [...LIQUID, "meta_harness", "installer"]],
  [/^(meta-harness\/install\.sh|scripts\/package[-_]meta[-_]harness\.(mjs|py)|tests\/test_meta_harness_install\.py)$/, ["installer"]],
  [/^(liquid\/llama\.lock|scripts\/build-llama\.mjs)$/, ["rust", "macos_app"]],
  [/^scripts\/check-llama-advisories\.mjs$/, ["rust"]],
  [/^(liquid\/viewers\.lock|tests\/(test_(macos_app_worker|office_viewer)\.py|office_worker\.mjs)|scripts\/(build-macos-app-worker\.sh|install-viewers\.mjs|check_release_bundle\.py))$/, ["macos_app"]],
  [/^scripts\/(check-dart-coverage|merge-dart-coverage|css-reference)\.mjs$/, ["flutter"]],
  [/\.(md|html)$|^(docs|tests)\/|^\.github\/(?!workflows\/)/, []],
  [/^scripts\/(code_comments\.py|mac_check\.py|native_test_failures\.py|design_tokens\.py|module_boundaries\.py|module_cycles\.txt|check-html-render\.mjs|check-decision-page\.mjs|list-tracked-files\.mjs|ci-runtime-summary\.mjs)$/, []],
];

function git(...args) {
  const result = spawnSync("git", args, { encoding: "utf8", stdio: ["ignore", "pipe", "inherit"] });
  if (result.error) throw result.error;
  return result;
}

export function classify(paths) {
  const jobs = new Set();
  let tooling = false;
  for (const path of paths) {
    const rule = RULES.find(([pattern]) => pattern.test(path));
    if (rule?.[1] === null) continue;
    tooling = true;
    for (const job of rule?.[1] ?? JOBS) jobs.add(job);
  }
  return { tooling, ...Object.fromEntries(JOBS.map((job) => [job, jobs.has(job)])) };
}

function base(eventName) {
  if (eventName === "workflow_dispatch") return "";
  const event = JSON.parse(readFileSync(process.env.GITHUB_EVENT_PATH, "utf8"));
  if (eventName === "pull_request") {
    const merge = git("rev-parse", "--verify", "--quiet", "HEAD^2").status === 0;
    return merge ? git("rev-parse", "HEAD^1").stdout.trim() : event.pull_request?.base?.sha;
  }
  if (eventName !== "push") throw new Error("Unsupported CI event");
  if (event.before !== "0".repeat(40) && git("cat-file", "-e", `${event.before}^{commit}`).status === 0) {
    return event.before;
  }
  const mergeBase = git("merge-base", "HEAD", "origin/main");
  if (mergeBase.status !== 0) throw new Error("Cannot find the branch's CI base");
  const sha = mergeBase.stdout.trim();
  return sha === git("rev-parse", "HEAD").stdout.trim() ? "" : sha;
}

async function main() {
  const sha = process.argv[2] ?? base(process.env.GITHUB_EVENT_NAME);
  if (typeof sha !== "string" || !/^([a-f0-9]{40})?$/i.test(sha)) {
    throw new Error("CI comparison requires a commit SHA");
  }
  let paths = ["Cargo.lock"];
  if (sha) {
    const diff = git("diff", "--name-only", "--no-renames", "-z", sha, "HEAD");
    if (diff.status !== 0) throw new Error("Cannot compare CI product changes");
    paths = diff.stdout.split("\0").filter(Boolean);
  }
  let scope = classify(paths);
  const env = process.env;
  if (env.GITHUB_EVENT_NAME === "push" && scope.tooling) {
    const [head, parent, tree] = git("show", "-s", "--format=%H%n%P%n%T", "HEAD").stdout.trim().split("\n");
    if (env.GITHUB_REF !== "refs/heads/main" || env.GITHUB_SHA !== head || sha !== parent) {
      console.error("Keeping all selected jobs: expected a single checked-out push to main");
    } else {
      const { reuse } = await import("./ci-main.mjs");
      scope = reuse({ repo: env.GITHUB_REPOSITORY, base: sha, sha: head, tree, paths, scope,
        rust: env.RUST_HASH, native: env.NATIVE_HASH, llama: env.LLAMA_HASH });
    }
  }
  const macos = env.GITHUB_EVENT_NAME !== "workflow_dispatch";
  if (!macos) scope = { ...scope, macos_app: false, installer: false };
  const outputs = { base: sha, ...scope, macos_rust: macos && (scope.rust || scope.installer),
    macos_liquid: macos && (scope.flutter || scope.macos_app) };
  outputs.product = JOBS.some((job) => outputs[job]);
  appendFileSync(
    process.env.GITHUB_OUTPUT,
    Object.entries(outputs).map(([key, value]) => `${key}=${value}`).join("\n") + "\n",
  );
}

if (import.meta.main) await main();
