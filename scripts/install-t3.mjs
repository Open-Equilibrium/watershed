#!/usr/bin/env node
import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, mkdtempDisposableSync, renameSync } from "node:fs";
import { join } from "node:path";
import { downloadLocked, lockLines } from "./locked-download.mjs";

const [folder, ...extra] = process.argv.slice(2);
if (!folder || extra.length) {
  throw new Error("usage: install-t3.mjs <folder>");
}
const pin = "../meta-harness/t3.lock";
const lock = new Map(lockLines(new URL(pin, import.meta.url)));
const version = lock.get("version");
const platform = `${process.platform}-${process.arch}`;
const expected = lock.get(platform);
if (!version || !expected) throw new Error(`${pin} pins no archive for ${platform}`);
const name = `t3-${version}-${platform}`;
const extension = process.platform === "win32" ? "zip" : "tar.gz";
const url = `https://github.com/pingdotgg/t3code/releases/download/v${version}/${name}.${extension}`;
mkdirSync(folder, { recursive: true });
using temp = mkdtempDisposableSync(join(folder, ".download-"));
const archive = join(temp.path, "archive");
await downloadLocked({ name, url, file: archive, algorithm: "sha-256", encoding: "hex", expected });
const file = join(folder, name + "." + extension);
renameSync(archive, file);
const tar = process.platform === "win32" ? join(process.env.SystemRoot ?? "C:\\Windows", "System32", "tar.exe") : "tar";
const target = join(folder, name);
mkdirSync(target, { recursive: true });
execFileSync(tar, ["-xf", file, "-C", target, "--strip-components=1"]);
const program = join(target, process.platform === "win32" ? "t3.exe" : "t3");
if (!existsSync(program)) throw new Error(`the archive ${name} has no ${program}`);
process.stdout.write(program);
