import { execFileSync, spawn, spawnSync } from "node:child_process";
import { once } from "node:events";
import { existsSync } from "node:fs";
import { basename, dirname, join, relative, sep } from "node:path";
import { classify } from "./ci-product-scope.mjs";

const root = join(import.meta.dirname, "..");
const app = "liquid/app/";
const impeller = ["css_conformance_paint", "css_conformance_replaced", "css_glass"].map(name => `test/${name}_test.dart`);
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
      else for (const pkg of packages) selected.add(pkg.name);
      if (skill(path)) selected.add("liquid_bridge");
    }
    for (const name of selected) {
      for (const pkg of packages) if (pkg.dependencies.some(dep => dep.name === name)) selected.add(pkg.name);
    }
  }
  const flutter = selected.has("liquid_bridge") || code.some(p => /^scripts\/(check-dart-coverage|css-reference)\.mjs$/.test(p))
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
const buildWorker = () =>
  run("cargo", "build", "--locked", "-p", "liquid-app-runtime", "--features", "worker,unconfined-for-tests");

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
      (ci && !["rust", "windows", "coverage", "python", "flutter", "dart-coverage"].includes(suite))) {
    throw new Error("usage: node scripts/gate.mjs [--plan] [base|--all] | --ci <suite>");
  }
  process.env.CARGO_TARGET_DIR = join(root, "target");
  const runner = 'target."cfg(all())".runner = ' + JSON.stringify(["node", join(root, "scripts/run-isolated-rust-test.mjs")]);
  const nextest = ["cargo", "nextest", "run", "--no-fail-fast", "--config", runner, "--locked", "--all-targets"];
  if (suite === "coverage") {
    if (!process.env.COVERAGE_EXCLUSIONS?.trim()) throw new Error("COVERAGE_EXCLUSIONS is required for Rust coverage");
    return run("bash", "-ec", `
      flags=$(cargo llvm-cov show-env --sh)
      eval "$flags"
      cargo llvm-cov clean --workspace
      cargo build -p liquid-app-runtime --features worker,unconfined-for-tests --locked
      "$@"
      cargo llvm-cov report --fail-under-lines 85 --ignore-filename-regex "$COVERAGE_EXCLUSIONS" --show-missing-lines
    `, "coverage", ...nextest, "--workspace", "--all-features");
  }
  if (suite === "dart-coverage") {
    buildWorker();
    run("flutter", "test", "--concurrency=3", "--coverage");
    return run("node", "scripts/check-dart-coverage.mjs");
  }
  const base = ci ? process.env.GATE_BASE : (mode === "--plan" ? arg : mode) ?? "origin/main";
  const plan = select(changes(base === "--all" ? null : base, ci));
  if (suite === "flutter" && !plan.flutter.length) plan.flutter = ["test"];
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
  const flutter = (!ci || suite === "flutter") && plan.flutter.length;
  if (flutter || (rust && packages.some(name => name.startsWith("liquid")))) buildWorker();
  const python = (!ci || suite === "python") && plan.python &&
    test("node", "scripts/run-python.mjs", "-m", "unittest", "discover", "-s", "tests", "-p", "test_*.py");
  if (rust) await test(...nextest, ...(ci ? [] : ["--profile", "local"]),
    ...packages.flatMap(name => ["-p", name]), ...(windows ? [] : ["--all-features"]));
  await python;
  if (!ci && flutter) {
    run("flutter", "pub", "get", "--enforce-lockfile");
    run("flutter", "analyze");
  }
  if (flutter) await test("flutter", "test", "--concurrency=3", ...plan.flutter);
  const drawn = plan.flutter.includes("test") ? impeller : plan.flutter.filter(name => impeller.includes(name));
  if (flutter && drawn.length && process.platform === "darwin") await test("flutter", "test", "--enable-impeller", ...drawn);
}

if (import.meta.main) await main(process.argv.slice(2));
