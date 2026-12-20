#!/usr/bin/env node
import { createHash } from "node:crypto";
import { execFileSync } from "node:child_process";
import { mkdirSync, mkdtempDisposableSync, readFileSync, renameSync, createWriteStream } from "node:fs";
import { Readable } from "node:stream";
import { pipeline } from "node:stream/promises";
import { join } from "node:path";

const [folder] = process.argv.slice(2);
if (!folder) throw new Error("usage: install-t3.mjs <folder>");
const lock = new Map(readFileSync(new URL("../meta-harness/t3.lock", import.meta.url), "utf8")
  .split("\n").filter(line => line.trim() && !line.startsWith("#")).map(line => line.trim().split(/\s+/)));
const version = lock.get("version");
const platform = `${process.platform}-${process.arch}`;
const expected = lock.get(platform);
if (!version || !expected) throw new Error(`t3.lock pins no archive for ${platform}`);
const name = `t3-${version}-${platform}`;
const extension = process.platform === "win32" ? "zip" : "tar.gz";
const url = `https://github.com/pingdotgg/t3code/releases/download/v${version}/${name}.${extension}`;
const response = await fetch(url);
if (!response.ok) throw new Error(`download ${url}: ${response.status}`);
mkdirSync(folder, { recursive: true });
using temp = mkdtempDisposableSync(join(folder, ".download-"));
const archive = join(temp.path, "archive");
const hash = createHash("sha256");
const stream = Readable.fromWeb(response.body).on("data", chunk => hash.update(chunk));
await pipeline(stream, createWriteStream(archive));
if (hash.digest("hex") !== expected) throw new Error(name + " failed SHA-256 verification");
const file = join(folder, name + "." + extension);
renameSync(archive, file);
const tar = process.platform === "win32" ? join(process.env.SystemRoot ?? "C:\\Windows", "System32", "tar.exe") : "tar";
execFileSync(tar, ["-xf", file, "-C", folder]);
process.stdout.write(join(folder, name, process.platform === "win32" ? "t3.exe" : "t3"));
