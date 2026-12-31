#!/usr/bin/env node
import { createHash } from "node:crypto";
import { execFileSync } from "node:child_process";
import { mkdirSync, mkdtempDisposableSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, posix } from "node:path";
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
const lock = join(office, "../../../viewers.lock");
const INPUTS = ["../../../viewers.lock", "../../../../scripts/install-viewers.mjs"];
const LEFT_OUT = "NotoSerifSC-Regular.otf.zst";
const DIAGRAMS = "../previews/pele.js";
const PDF = "../previews/pdf.pack";
const INVENTORY = "engine/installed.txt";
const packs = Object.keys(KINDS).map(kind => `engine/${kind}.pack`);
const digest = content => createHash("sha256").update(content).digest("hex");
const digestOf = path => digest(readFileSync(join(office, path)));
const GENERATED = /^(?:engine\/\w+\.pack|fonts\/[\w.-]+\.zst|\.\.\/previews\/(?:pele\.js|pdf\.pack))$/;

function inventoried() {
  try {
    return new Map(readFileSync(join(office, INVENTORY), "utf8").trimEnd().split("\n").map(line => line.split("  ").reverse()));
  } catch {
    return new Map();
  }
}

function installed() {
  const held = inventoried();
  try {
    return [...INPUTS, ...packs, DIAGRAMS, PDF].every(path => held.has(path)) && [...held].every(([path, sum]) => sum === digestOf(path));
  } catch {
    return false;
  }
}
if (installed()) process.exit(0);

const inputs = INPUTS.map(path => [path, digestOf(path)]);
using temp = mkdtempDisposableSync(join(tmpdir(), "liquid-viewer-"));
const folder = name => join(temp.path, name);
const manifests = new Map();
await Promise.all(lockLines(lock).map(async ([name, , url, expected]) => {
  const short = name.replace(SCOPE, "");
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
  return compress(names, files);
}

function compress(names, files) {
  const list = JSON.stringify({ names, files: [...files].map(([path, content]) => [path, content.length]) });
  return gzipSync(Buffer.concat([Buffer.from(list + "\n"), ...files.values()]), { level: 9 });
}

const outputs = new Map(Object.entries(KINDS).map(([kind, wanted]) => [`engine/${kind}.pack`, pack(wanted)]));
for (const name of ["fonts", "fonts-latin", "fonts-cjk"]) {
  for (const file of readdirSync(join(folder(name), "assets"))) {
    if (file.endsWith(".zst") && file !== LEFT_OUT) outputs.set(`fonts/${file}`, readFileSync(join(folder(name), "assets", file)));
  }
}
const pdf = folder("pdfjs-dist");
const pdfFiles = [
  "build/pdf.min.mjs", "build/pdf.worker.min.mjs", "wasm/jbig2.wasm", "wasm/openjpeg.wasm", "wasm/qcms_bg.wasm",
  ...readdirSync(join(pdf, "cmaps")).filter(file => file.endsWith(".bcmap")).map(file => `cmaps/${file}`),
  ...readdirSync(join(pdf, "standard_fonts")).filter(file => file.endsWith(".pfb")).map(file => `standard_fonts/${file}`),
];
outputs.set(PDF, compress({}, new Map(pdfFiles.map(file => [file, readFileSync(join(pdf, file))]))));
outputs.set(DIAGRAMS, readFileSync(folder("pele/dist/pele.global.js")));
if (!installed()) {
  for (const path of [INVENTORY, ...outputs.keys()]) mkdirSync(dirname(join(office, path)), { recursive: true });
  for (const path of inventoried().keys()) {
    if (GENERATED.test(path) && !outputs.has(path)) rmSync(join(office, path), { force: true });
  }
  for (const [path, content] of outputs) writeFileSync(join(office, path), content);
  const inventory = [...inputs, ...[...outputs].map(([path, content]) => [path, digest(content)])];
  writeFileSync(join(office, INVENTORY), inventory.map(([path, sum]) => `${sum}  ${path}\n`).join(""));
}
