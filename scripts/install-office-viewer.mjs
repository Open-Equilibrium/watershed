#!/usr/bin/env node
import { createHash } from "node:crypto";
import { execFileSync } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync, mkdtempDisposableSync, readFileSync, readdirSync, renameSync, rmSync, writeFileSync } from "node:fs";
import { join, posix } from "node:path";
import { setTimeout } from "node:timers/promises";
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
const lock = join(office, "../../../office.lock");
const INPUTS = ["../../../office.lock", "../../../../scripts/install-office-viewer.mjs"];
const INVENTORY = "installed.txt";
const digest = path => createHash("sha256").update(readFileSync(path)).digest("hex");

function installed() {
  const stamp = join(office, "engine", INVENTORY);
  if (!existsSync(stamp)) return false;
  const held = readFileSync(stamp, "utf8").trimEnd().split("\n").map(line => line.split("  "));
  return INPUTS.every((path, at) => held[at]?.[1] === path)
    && held.every(([expected, path]) => existsSync(join(office, path)) && digest(join(office, path)) === expected);
}
if (installed()) process.exit(0);

const claim = join(office, ".install-claim");
const claimed = () => {
  try {
    const holder = Number(readFileSync(claim, "utf8"));
    return holder === 0 || process.kill(holder, 0);
  } catch (error) {
    return error.code === "EPERM";
  }
};
for (const until = Date.now() + 10 * 60_000; ;) {
  try {
    writeFileSync(claim, `${process.pid}`, { flag: "wx" });
    break;
  } catch (error) {
    if (error.code !== "EEXIST") throw error;
  }
  if (!claimed()) rmSync(claim, { force: true });
  else if (Date.now() > until) throw new Error(`another installation holds ${claim}`);
  else await setTimeout(100);
}
process.on("exit", () => rmSync(claim, { force: true }));
if (installed()) process.exit(0);
for (const file of readdirSync(office)) {
  if (file.startsWith(".install-") && !claim.endsWith(file)) rmSync(join(office, file), { recursive: true });
}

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

const parts = ["fonts", "engine"];
for (const part of parts) {
  mkdirSync(folder(`new/${part}`), { recursive: true });
  copyFileSync(join(office, part, "LICENSE"), folder(`new/${part}/LICENSE`));
}
for (const [kind, wanted] of Object.entries(KINDS)) writeFileSync(folder(`new/engine/${kind}.pack`), pack(wanted));
for (const name of ["fonts", "fonts-latin", "fonts-cjk"]) {
  for (const file of readdirSync(join(folder(name), "assets"))) {
    if (file.endsWith(".zst")) copyFileSync(join(folder(name), "assets", file), folder(`new/fonts/${file}`));
  }
}
const inventory = [
  ...INPUTS.map(path => [digest(join(office, path)), path]),
  ...parts.flatMap(part => readdirSync(folder(`new/${part}`)).sort().map(file => [digest(folder(`new/${part}/${file}`)), `${part}/${file}`])),
];
writeFileSync(folder(`new/engine/${INVENTORY}`), inventory.map(line => line.join("  ") + "\n").join(""));

mkdirSync(folder("old"));
const moved = [];
const move = (from, to) => {
  renameSync(from, to);
  moved.push([from, to]);
};
try {
  for (const part of parts) {
    move(join(office, part), folder(`old/${part}`));
    move(folder(`new/${part}`), join(office, part));
  }
} catch (error) {
  for (const [from, to] of moved.reverse()) renameSync(to, from);
  throw error;
}
