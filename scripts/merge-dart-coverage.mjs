import { globSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { join, sep } from "node:path";
import { requireShards } from "./gate.mjs";

const app = join(import.meta.dirname, "../liquid/app");
const kept = join(app, "coverage/shards");
const shards = readdirSync(kept).sort();
requireShards(shards, "");

const expected = globSync("test/**/*_test.dart", { cwd: app }).map(path => path.split(sep).join("/")).sort();
const ran = shards.flatMap(name => JSON.parse(readFileSync(join(kept, name, "tests.json"), "utf8"))).sort();
if (JSON.stringify(ran) !== JSON.stringify(expected)) throw new Error("the shards did not run every test file exactly once");

const files = new Map();
for (const name of shards) {
  const path = join(kept, name, "lcov.info");
  let lines;
  let measured = 0;
  for (const line of readFileSync(path, "utf8").split(/\r?\n/)) {
    const [, number, hits] = /^DA:(\d+),(\d+)$/.exec(line) ?? [];
    if (line.startsWith("SF:") && !lines) {
      const file = line.slice(3);
      lines = files.get(file) ?? new Map();
      files.set(file, lines);
    } else if (hits && lines) {
      lines.set(number, (lines.get(number) ?? 0) + Number(hits));
      measured++;
    } else if (line === "end_of_record" && lines) {
      lines = undefined;
    } else if (line && !(lines && /^L[FH]:\d+$/.test(line))) {
      throw new Error(`malformed Dart coverage record in ${path}: ${line}`);
    }
  }
  if (lines || !measured) throw new Error(`incomplete Dart coverage in ${path}`);
}

const record = ([file, lines]) => [`SF:${file}`, ...[...lines].map(([number, hits]) => `DA:${number},${hits}`),
  `LF:${lines.size}`, `LH:${[...lines.values()].filter(hits => hits > 0).length}`, "end_of_record", ""].join("\n");
writeFileSync(join(app, "coverage/lcov.info"), [...files].map(record).join(""));
