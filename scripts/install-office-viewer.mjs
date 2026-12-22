#!/usr/bin/env node
import { createHash } from "node:crypto";
import { execFileSync } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync, mkdtempDisposableSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { basename, join, posix } from "node:path";
import { fileURLToPath } from "node:url";
import { gzipSync } from "node:zlib";
import { downloadLocked, lockLines } from "./locked-download.mjs";

const SCOPE = "@betteroffice/";
const KINDS = {
  docx: {
    roots: ["docx/editor", "docx/layout", "docx/layout/render", "docx/yrs", "fonts"],
    binaries: ["docx/dist/generated/edit/docx_edit_bg.wasm"],
  },
  xlsx: {
    roots: ["xlsx", "xlsx/headless", "fonts"],
    binaries: ["xlsx/dist/generated/xlsx_wasm_lean_bg.wasm"],
  },
  pptx: {
    roots: ["pptx", "fonts"],
    binaries: ["pptx/dist/generated/pptx_wasm_lean_bg.wasm", "pptx/dist/generated/metafile_svg_wasm_bg.wasm"],
  },
};
const IMPORT = /(?:(?:^|[;}\s])(?:import|export)\s*(?:[\w*{}\s,$]+?\s*from\s*)?|\bimport\(\s*)["']([^"'\n]+)["']/g;
const office = fileURLToPath(new URL("../liquid/app/assets/office/", import.meta.url));
const lock = new URL("../liquid/office.lock", import.meta.url);
const pinned = createHash("sha256").update(readFileSync(lock)).update(readFileSync(fileURLToPath(import.meta.url))).digest("hex");
const stamp = join(office, "engine", "installed.txt");
if (existsSync(stamp) && readFileSync(stamp, "utf8") === pinned) process.exit(0);

using temp = mkdtempDisposableSync(join(office, ".install-"));
const folder = name => join(temp.path, name);
const manifests = new Map();
await Promise.all(lockLines(lock).map(async ([name, , url, expected]) => {
  const short = name.slice(SCOPE.length);
  const archive = folder(`${short}.tgz`);
  await downloadLocked({ name, url, file: archive, algorithm: "sha-512", encoding: "base64", expected });
  mkdirSync(folder(short));
  execFileSync("tar", ["-xzf", archive, "-C", folder(short), "--strip-components", "1"]);
  manifests.set(short, JSON.parse(readFileSync(join(folder(short), "package.json"), "utf8")));
}));

function locate(name, from) {
  if (name.startsWith(".")) return posix.join(posix.dirname(from), name);
  if (!name.startsWith(SCOPE)) return null;
  const [short, ...rest] = name.slice(SCOPE.length).split("/");
  const target = manifests.get(short)?.exports[[".", ...rest].join("/")]?.import;
  return target ? posix.join(short, target) : null;
}

function pack({ roots, binaries }) {
  const names = {};
  const files = new Map();
  const visit = path => {
    if (files.has(path)) return;
    const content = readFileSync(folder(path));
    files.set(path, content);
    for (const [, name] of content.toString().matchAll(IMPORT)) {
      const target = locate(name, path);
      if (!target) continue;
      if (!name.startsWith(".")) names[name] = target;
      visit(target);
    }
  };
  for (const root of roots) {
    names[SCOPE + root] = locate(SCOPE + root);
    visit(names[SCOPE + root]);
  }
  for (const path of [...binaries, "fonts/dist/decoder/fontpack.wasm"]) files.set(path, readFileSync(folder(path)));
  const list = JSON.stringify({ names, files: [...files].map(([path, content]) => [path, content.length]) });
  return gzipSync(Buffer.concat([Buffer.from(list + "\n"), ...files.values()]), { level: 9 });
}

for (const part of ["engine", "fonts"]) {
  const target = join(office, part);
  mkdirSync(target, { recursive: true });
  for (const file of readdirSync(target)) if (!file.startsWith("LICENSE")) rmSync(join(target, file));
}
for (const [kind, parts] of Object.entries(KINDS)) writeFileSync(join(office, "engine", `${kind}.pack`), pack(parts));
for (const name of ["fonts", "fonts-latin", "fonts-cjk"]) {
  for (const file of readdirSync(join(folder(name), "assets"))) {
    if (file.endsWith(".zst")) copyFileSync(join(folder(name), "assets", file), join(office, "fonts", basename(file)));
  }
}
writeFileSync(stamp, pinned);
