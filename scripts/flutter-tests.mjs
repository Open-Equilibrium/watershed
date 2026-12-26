import { spawnSync } from "node:child_process";
import { existsSync, globSync, mkdtempSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { join, relative, sep } from "node:path";

export const app = join(import.meta.dirname, "../liquid/app");
const processes = 3;
const filesPerEntry = 15;
const slow = { "test/host_separation_test.dart": 20 };
const alone = /^@(?:Tags|TestOn|Timeout|Retry|Skip|OnPlatform)\(|\bFontLoader\(/m;

const inApp = path => relative(app, path).split(sep).join("/");

export const testFiles = () => globSync("test/**/*_test.dart", { cwd: app }).map(path => path.split(sep).join("/")).sort();

export const weighed = paths => paths.map(path => ({ path, size: statSync(join(app, path)).size * (slow[path] ?? 1) }));

export function share(files, total) {
  const mean = files.reduce((sum, { size }) => sum + size, 0) / files.length;
  const parts = Array.from({ length: total }, () => ({ weight: 0, paths: [] }));
  for (const { path, size } of files.toSorted((a, b) => b.size - a.size || (a.path < b.path ? -1 : 1))) {
    const lightest = parts.reduce((a, b) => (b.weight < a.weight ? b : a));
    lightest.weight += size + mean;
    lightest.paths.push(path);
  }
  return parts.map(({ paths }) => paths);
}

export const merge = files => share(files, Math.max(processes, Math.ceil(files.length / filesPerEntry))).filter(part => part.length);

export const entry = paths => `import 'package:flutter_test/flutter_test.dart';

${paths.map((path, i) => `import '../${path.slice("test/".length)}' as file${i};`).join("\n")}

void main() {
${paths.map((path, i) => `  group('${path}', file${i}.main);`).join("\n")}
}
`;

export function outcome(report, paths) {
  const suites = {}, tests = {}, ran = new Set(), skipped = [], failed = [];
  for (const line of report.split("\n").filter(Boolean)) {
    const { type, suite, test, testID, hidden, skipped: skip, result } = JSON.parse(line);
    if (type === "suite") suites[suite.id] = inApp(suite.path);
    if (type === "testStart") {
      const path = suites[test.suiteID];
      const merged = paths.includes(path) ? undefined : paths.find(file => test.name.startsWith(`${file} `));
      tests[test.id] = merged ? { path: merged, name: test.name.slice(merged.length + 1) } : { path, name: test.name };
    }
    if (type !== "testDone" || hidden) continue;
    ran.add(tests[testID].path);
    if (skip) skipped.push(tests[testID]);
    if (result && result !== "success") failed.push(tests[testID]);
  }
  return { ran, skipped, failed };
}

export function flutterTests(paths, ...args) {
  const folder = mkdtempSync(join(app, "test/.merged-"));
  const report = join(folder, "report.json");
  const merged = paths.length > processes ? paths.filter(path => !alone.test(readFileSync(join(app, path), "utf8"))) : [];
  try {
    const entries = merge(weighed(merged)).map((part, i) => {
      const file = join(folder, `entry${i + 1}.dart`);
      writeFileSync(file, entry(part.sort()));
      return inApp(file);
    });
    const { status } = spawnSync("flutter", ["test", `--concurrency=${processes}`, "--file-reporter", `json:${report}`, ...args,
      ...entries, ...paths.filter(path => !merged.includes(path))], { cwd: app, stdio: "inherit" });
    const result = outcome(existsSync(report) ? readFileSync(report, "utf8") : "", paths);
    if (result.failed.length) console.error(`Failed tests:\n${result.failed.map(({ path, name }) => `${path}: ${name}`).join("\n")}`);
    return { ...result, passed: status === 0 };
  } finally {
    rmSync(folder, { recursive: true, force: true });
  }
}

if (import.meta.main) {
  const given = process.argv.slice(2);
  const paths = given.filter(arg => arg.endsWith("_test.dart"));
  const { passed } = flutterTests(paths.length ? paths : testFiles(), ...given.filter(arg => !paths.includes(arg)));
  if (!passed) process.exitCode = 1;
}
