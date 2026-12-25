import { execFileSync, spawn, spawnSync } from "node:child_process";
import { once } from "node:events";
import { cpSync, existsSync, globSync, mkdirSync, readFileSync, readdirSync, rmSync, statSync, writeFileSync } from "node:fs";
import { basename, dirname, join, relative, sep } from "node:path";
import { classify } from "./ci-product-scope.mjs";

const root = join(import.meta.dirname, "..");
const app = "liquid/app/";
const impeller = ["css_conformance_paint", "css_conformance_replaced", "css_glass"].map(name => `test/${name}_test.dart`);
const hostUse = /\bPlatform\.\w|\bProcess\.(run|start)|\bsystemTemp\b|\b(File|Directory|Link)\((?!'[^$'])|@TestOn\b|\btestOn:/;
const bridgeTest = "test/core_workspace_test.dart";
const slow = { "test/host_separation_test.dart": 20 };
const cargo = (...args) => execFileSync("cargo", args, { cwd: root, encoding: "utf8" });
const git = (...args) => execFileSync("git", args, { cwd: root, encoding: "utf8" }).split("\0").filter(Boolean);

function dartTests(paths) {
  if (!paths.length) return [];
  if (!paths.every(p => /^liquid\/app\/test\/[\w/.-]+_test\.dart$/.test(p) && existsSync(join(root, p)))) return ["test"];
  const refs = spawnSync("git", ["grep", "--untracked", "-qF", ...paths.flatMap(p => ["-e", basename(p)]),
    "--", "liquid/app/test/**/*.dart", "liquid/app/test/*.dart"], { cwd: root });
  return refs.status === 1 ? paths.map(p => p.slice(app.length)).sort() : ["test"];
}

export function select(paths) {
  const skill = p => p.startsWith("liquid/liquid-cli/skills/");
  const code = paths.filter(p => skill(p) || !/\.(?:md|html)$/.test(p) || /^(?:liquid\/app|[^/]+\/[^/]+\/(?:src|tests))\//.test(p));
  const sources = code.filter(p => !p.startsWith(app) && classify([p]).rust);
  const selected = new Set();
  if (sources.length) {
    const { packages } = JSON.parse(cargo("metadata", "--locked", "--format-version=1", "--no-deps"));
    for (const path of sources) {
      const owner = packages.find(pkg => path.startsWith(relative(root, dirname(pkg.manifest_path)).split(sep).join("/") + "/"));
      if (owner) selected.add(owner.name);
      else if (path === "meta-harness/t3.lock") selected.add("meta-harness-core");
      else if (/^(liquid\/llama\.lock|scripts\/(build-llama|check-llama-advisories)\.mjs)$/.test(path)) selected.add("liquid-model-runtime");
      else for (const pkg of packages) selected.add(pkg.name);
      if (skill(path)) selected.add("liquid_bridge");
    }
    for (const name of selected) {
      for (const pkg of packages) if (pkg.dependencies.some(dep => dep.name === name)) selected.add(pkg.name);
    }
  }
  const flutter = selected.has("liquid_bridge") || code.some(p => /^scripts\/(check-dart-coverage|merge-dart-coverage|css-reference)\.mjs$/.test(p))
    ? ["test"] : dartTests(code.filter(p => p.startsWith(app)));
  return { rust: [...selected].sort(), flutter, python: classify(paths).tooling };
}

function changes(base, ci) {
  if (base == null || (ci && base === "")) return ["Cargo.toml"];
  const sha = git("rev-parse", "--verify", "--end-of-options", base + "^{commit}")[0].trim();
  const tracked = git("diff", "--no-renames", "--name-only", "-z", ...(ci ? [sha, "HEAD"] : ["--merge-base", sha]), "--");
  return ci ? tracked : tracked.concat(git("ls-files", "-zo", "--exclude-standard"));
}

const options = cmd => ({ cwd: cmd === "flutter" ? join(root, app) : root, stdio: "inherit" });
const run = (cmd, ...args) => execFileSync(cmd, args, options(cmd));

function shard() {
  const [, index, total] = /^([1-9]\d*)\/([1-9]\d*)$/.exec(process.env.SHARD ?? "") ?? [];
  if (!total || Number(index) > Number(total)) throw new Error("SHARD must be <index>/<total>");
  return { index: Number(index), total: Number(total), name: `${index}-of-${total}` };
}

export function shardFiles(files, { index, total }) {
  const mean = files.reduce((sum, { size }) => sum + size, 0) / files.length;
  const shards = Array.from({ length: total }, () => ({ weight: 0, paths: [] }));
  for (const { path, size } of files.toSorted((a, b) => b.size - a.size || (a.path < b.path ? -1 : 1))) {
    const lightest = shards.reduce((a, b) => (b.weight < a.weight ? b : a));
    lightest.weight += size + mean;
    lightest.paths.push(path);
  }
  return shards[index - 1].paths;
}

export function requireShards(files, suffix) {
  const total = Number(files[0]?.match(/^1-of-([1-9]\d*)/)?.[1] ?? 0);
  const names = Array.from({ length: total }, (_, i) => `${i + 1}-of-${total}${suffix}`);
  if (!total || files.length !== total || names.some(name => !files.includes(name))) {
    throw new Error(`coverage needs every shard, found: ${files.join(", ") || "none"}`);
  }
}

function emptyFolder(path) {
  rmSync(path, { recursive: true, force: true });
  mkdirSync(path, { recursive: true });
}

function markTarget() {
  const target = join(root, "target");
  mkdirSync(target, { recursive: true });
  writeFileSync(join(target, "CACHEDIR.TAG"), "Signature: 8a477f597d28d172789f06886806bc55\n");
}

const testFiles = () => globSync("test/**/*_test.dart", { cwd: join(root, app) }).map(p => p.split(sep).join("/")).sort();

export function platformTests(sources) {
  if (!(bridgeTest in sources)) throw new Error(`${bridgeTest} must prove that the bridge library loads`);
  return Object.keys(sources).filter(path => path === bridgeTest || hostUse.test(sources[path])).sort();
}

const drawnTests = paths => paths.filter(path => impeller.includes(path));

function hostTests() {
  const files = testFiles();
  const platform = platformTests(Object.fromEntries(files.map(path => [path, readFileSync(join(root, app, path), "utf8")])));
  return [...new Set([...platform, ...drawnTests(files)])].sort();
}

function flutterTest(paths, runElsewhere, ...args) {
  const report = join(root, app, "coverage/report.json");
  mkdirSync(dirname(report), { recursive: true });
  run(...appWorker);
  run("flutter", "test", "--concurrency=3", "--file-reporter", `json:${report}`, ...args, ...paths);
  const suites = {}, tests = {}, ran = new Set(), skipped = [];
  for (const line of readFileSync(report, "utf8").split("\n").filter(Boolean)) {
    const { type, suite, test, testID, hidden, skipped: skip } = JSON.parse(line);
    if (type === "suite") suites[suite.id] = relative(join(root, app), suite.path).split(sep).join("/");
    if (type === "testStart") tests[test.id] = { path: suites[test.suiteID], name: test.name };
    if (type === "testDone" && !hidden) {
      const { path, name } = tests[testID];
      ran.add(path);
      if (skip) skipped.push({ path, name });
    }
  }
  const missing = [...paths.filter(path => !ran.has(path)).map(path => ({ path, name: "no test ran" })), ...skipped]
    .filter(({ path }) => !runElsewhere.includes(path));
  if (missing.length) throw new Error(`tests that run on no host:\n${missing.map(({ path, name }) => `${path}: ${name}`).join("\n")}`);
}

const appWorker = ["cargo", "build", "--locked", "-p", "liquid-app-runtime", "--features", "worker,unconfined-for-tests"];

function dartShard() {
  const part = shard();
  const files = testFiles();
  const paths = shardFiles(files.map(path => ({ path, size: statSync(join(root, app, path)).size * (slow[path] ?? 1) })), part);
  if (!paths.length) throw new Error(`shard ${part.name} has no tests`);
  console.log(`Shard ${part.name}: ${paths.length} of ${files.length} test files`);
  flutterTest(paths, hostTests(), "--coverage");
  const kept = join(root, app, "coverage/shards", part.name);
  emptyFolder(kept);
  cpSync(join(root, app, "coverage/lcov.info"), join(kept, "lcov.info"));
  writeFileSync(join(kept, "tests.json"), JSON.stringify(paths));
}

async function test(cmd, ...args) {
  console.time(cmd + " tests");
  const [code] = await once(spawn(cmd, args, options(cmd)), "close");
  console.timeEnd(cmd + " tests");
  if (code !== 0) process.exitCode = code || 1;
}

async function main([mode, arg, extra]) {
  const ci = mode === "--ci";
  const suite = ci ? arg : "local";
  if (extra || (arg && !ci && mode !== "--plan") ||
      (ci && !["rust", "windows", "coverage", "rust-shard", "rust-coverage", "python", "flutter-platform", "dart-shard", "dart-coverage"].includes(suite))) {
    throw new Error("usage: node scripts/gate.mjs [--plan] [base|--all] | --ci <suite>");
  }
  process.env.CARGO_TARGET_DIR = join(root, "target");
  const runner = 'target."cfg(all())".runner = ' + JSON.stringify(["node", join(root, "scripts/run-isolated-rust-test.mjs")]);
  const nextest = ["cargo", "nextest", "run", "--no-fail-fast", "--config", runner, "--locked", "--all-targets"];
  if (["coverage", "rust-shard", "rust-coverage"].includes(suite)) {
    if (!process.env.COVERAGE_EXCLUSIONS?.trim()) throw new Error("COVERAGE_EXCLUSIONS is required for Rust coverage");
    const environment = `
      flags=$(cargo llvm-cov show-env --sh)
      eval "$flags"`;
    const tests = `${environment}
      cargo llvm-cov clean --workspace
      cargo build -p liquid-app-runtime --features worker,unconfined-for-tests --locked
      "$@"`;
    const report = 'cargo llvm-cov report --failure-mode all --fail-under-lines 85 --ignore-filename-regex "$COVERAGE_EXCLUSIONS" --show-missing-lines';
    const suiteTests = [...nextest, "--workspace", "--all-features"];
    if (suite !== "rust-coverage") markTarget();
    if (suite === "coverage") return run("bash", "-ec", `${tests}\n${report}`, suite, ...suiteTests);
    const shards = join(root, "target/shards");
    if (suite === "rust-coverage") {
      requireShards(readdirSync(shards).filter(name => name.endsWith(".profraw")).sort(), ".profraw");
      return run("bash", "-eo", "pipefail", "-c", `
      zstd -dc target/shards/objects.tar.zst | tar -xf -
      mv target/shards/*.profraw target/${environment}
      ${report}`);
    }
    const part = shard();
    emptyFolder(shards);
    return run("bash", "-eo", "pipefail", "-c", `${tests} --partition "slice:$SHARD"
      profdata=("$(rustc --print sysroot)"/lib/rustlib/*/bin/llvm-profdata)
      "\${profdata[0]}" merge --failure-mode=all -sparse -o "target/shards/${part.name}.profraw" target/*.profraw
      if [ ${part.index} = ${part.total} ]; then
        find target/debug -type f -perm -u+x ! -name '*.d' ! -path 'target/debug/build/*' -print0 |
          tar --null -cf - --files-from - | zstd -T0 -1 -o target/shards/objects.tar.zst
      fi`, suite, ...suiteTests);
  }
  if (suite === "dart-shard") return dartShard();
  if (suite === "dart-coverage") {
    run("node", "scripts/merge-dart-coverage.mjs");
    return run("node", "scripts/check-dart-coverage.mjs");
  }
  const base = ci ? process.env.GATE_BASE : (mode === "--plan" ? arg : mode) ?? "origin/main";
  const plan = select(changes(base === "--all" ? null : base, ci));
  if (suite === "flutter-platform") {
    const all = hostTests();
    const changed = all.filter(path => plan.flutter.includes(path));
    plan.flutter = changed.length ? changed : all;
  }
  console.log(JSON.stringify(plan));
  if (mode === "--plan") return;
  if (!ci && plan.rust.length) {
    run("cargo", "fmt", "--all", "--check");
    run("cargo", "clippy", "--locked", "--workspace", "--all-targets", "--all-features", "--", "-D", "warnings");
  }
  const windows = suite === "windows";
  const suitePackages = names => names.filter(name => !windows || name.startsWith("meta-harness-"));
  let packages = suitePackages(plan.rust);
  if ((windows || suite === "rust") && !packages.length) packages = suitePackages(select(["Cargo.toml"]).rust);
  const rust = (!ci || suite === "rust" || windows) && packages.length;
  if (rust && packages.some(name => name.startsWith("liquid"))) {
    run(...appWorker);
  }
  if (windows) run("cargo", "build", "--locked", "-p", "liquid-cli");
  const python = (!ci || suite === "python") && plan.python &&
    test("node", "scripts/run-python.mjs", "-m", "unittest", "discover", "-s", "tests", "-p", "test_*.py");
  if (rust) await test(...nextest, ...(ci ? [] : ["--profile", "local"]),
    ...packages.flatMap(name => ["-p", name]), ...(windows ? [] : ["--all-features"]));
  await python;
  if (!ci && plan.flutter.length) {
    run("flutter", "pub", "get", "--enforce-lockfile");
    run("flutter", "analyze");
  }
  if (suite === "flutter-platform") {
    const drawn = drawnTests(plan.flutter);
    flutterTest(plan.flutter, drawn);
    if (drawn.length) flutterTest(drawn, [], "--enable-impeller");
    return;
  }
  if (!ci && plan.flutter.length) {
    run(...appWorker);
    await test("flutter", "test", "--concurrency=3", ...plan.flutter);
    const drawn = plan.flutter.includes("test") ? impeller : drawnTests(plan.flutter);
    if (drawn.length && process.platform === "darwin") await test("flutter", "test", "--enable-impeller", ...drawn);
  }
}

if (import.meta.main) await main(process.argv.slice(2));
