import { spawnSync } from "node:child_process";
import { appendFileSync, readFileSync } from "node:fs";
import { groups, reuse } from "./ci-main.mjs";

const JOBS = ["rust", "meta_harness", "flutter", "macos_app", "installer"];
const LIQUID = ["rust", "flutter", "macos_app"];
const RULES = [
  [/^(AGENTS\.md$|\.agents\/|\.codex\/)/, null],
  [/^liquid\/app\/(test|benchmarks)\//, ["flutter"]],
  [/^liquid\/app\/macos\//, ["macos_app"]],
  [/^(liquid\/app\/linux\/|scripts\/(package_liquid_deb\.py|logo-icons\.mjs)$)/, ["flutter"]],
  [/^liquid\/app\//, ["flutter", "macos_app"]],
  [/^liquid\/liquid-cli\/(?!skills\/)/, ["rust", "macos_app", "meta_harness"]],
  [/^liquid\/liquid-(app-runtime|channel)\//, [...LIQUID, "meta_harness"]],
  [/^liquid\/(hexane|liquid-[\w-]+)\//, LIQUID],
  [/^meta-harness\/meta-harness-(cli|launcher)\//, ["rust", "meta_harness"]],
  [/^(meta-harness\/meta-harness-core|shared\/(plain-files|stored-words|visible-text))\//, [...LIQUID, "meta_harness"]],
  [/^meta-harness\/t3\.lock$/, [...LIQUID, "meta_harness", "installer"]],
  [/^(meta-harness\/install\.sh|scripts\/package[-_]meta[-_]harness\.(mjs|py)|tests\/test_meta_harness_install\.py)$/, ["installer"]],
  [/^(liquid\/viewers\.lock|scripts\/install-viewers\.mjs)$/, ["flutter", "macos_app"]],
  [/^(tests\/(test_(macos_app_worker|office_viewer)\.py|office_worker\.mjs)|scripts\/(build-macos-app-worker\.sh|check_release_bundle\.py))$/, ["macos_app"]],
  [/^scripts\/(check-dart-coverage|merge-dart-coverage|css-reference)\.mjs$/, ["flutter"]],
  [/\.(md|html)$|^(docs|tests)\/|^\.github\/(?!workflows\/)/, []],
  [/^scripts\/(app_and_core\.py|code_comments\.py|mac_check\.py|native_test_failures\.py|design_tokens\.py|module_boundaries\.py|module_cycles\.txt|check-html-render\.mjs|check-decision-page\.mjs|list-tracked-files\.mjs|ci-runtime-summary\.mjs)$/, []],
];

const READERS = [
  [/^liquid\/app\/test\/css_conformance\//, ["liquid-app-runtime", "liquid-core", "liquid_bridge"]],
  [/^liquid\/app\/(assets\/fonts\/excalifont\.ttf|lib\/src\/theme\/tokens\.g\.dart)$/, ["liquid-app-runtime"]],
  [/^liquid\/liquid-cli\/skills\//, ["liquid_bridge", "meta-harness-core"]],
  [/^(meta-harness\/t3\.lock|scripts\/package[-_]meta[-_]harness\.(mjs|py)|THIRD_PARTY_NOTICES\.md)$/, ["meta-harness-core"]],
  [/^tests\/fixtures\/small\.sqlite$/, ["liquid_bridge"]],
];

export const readers = path => READERS.find(([pattern]) => pattern.test(path))?.[1] ?? [];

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
    if (readers(path).length) jobs.add("rust");
    if (readers(path).includes("meta-harness-core")) jobs.add("meta_harness");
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

function reusable(event, sha) {
  const env = process.env;
  if (event !== "push" && event !== "pull_request") return false;
  const [head, ...parents] = git("show", "-s", "--format=%H %P", "HEAD").stdout.trim().split(" ");
  const fork = event === "pull_request" &&
    JSON.parse(readFileSync(env.GITHUB_EVENT_PATH, "utf8")).pull_request?.head?.repo?.full_name !== env.GITHUB_REPOSITORY;
  const checkedOut = env.GITHUB_SHA === head && parents[0] === sha &&
    (event === "push" ? env.GITHUB_REF === "refs/heads/main" && parents.length === 1 : parents.length === 2);
  if (!fork && checkedOut) return true;
  console.error("Keeping all selected jobs: expected a push to main or the merge of a pull request from this repository");
  return false;
}

function main() {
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
  const event = env.GITHUB_EVENT_NAME;
  if (event === "workflow_dispatch") scope = { ...scope, macos_app: false, installer: false };
  let selected = groups(scope);
  if (event === "workflow_dispatch") selected = { ...selected, macos_rust: false, macos_liquid: false };
  if (scope.tooling && reusable(event, sha)) {
    const [head, tree] = git("show", "-s", "--format=%H%n%T", "HEAD").stdout.trim().split("\n");
    const history = git("rev-list", "--first-parent", "--max-count=30", sha).stdout.trim().split("\n");
    selected = reuse({ event, repo: env.GITHUB_REPOSITORY, base: sha, sha: head, tree, paths, history, selected,
      rust: env.RUST_HASH, native: env.NATIVE_HASH });
  }
  const outputs = { base: sha, ...scope, ...selected, product: JOBS.some((job) => scope[job]) };
  appendFileSync(
    process.env.GITHUB_OUTPUT,
    Object.entries(outputs).map(([key, value]) => `${key}=${value}`).join("\n") + "\n",
  );
}

if (import.meta.main) main();
