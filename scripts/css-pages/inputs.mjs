import { createHash } from "node:crypto";
import { existsSync, readdirSync, readFileSync, realpathSync, statSync } from "node:fs";
import { basename, dirname, join, relative, resolve, sep } from "node:path";
import { paletteOf } from "./chromium.mjs";

const HERE = import.meta.dirname;
const MADE = ["work", "chromium", "liquid", "results"];
export const PEELED = "-peeled";

const isUnseen = page => Number(page.match(/\d+$/)?.[0] ?? 1) % 3 === 0;

export function files(folder) {
  return readdirSync(folder, { recursive: true }).map(name => join(folder, name)).filter(path => statSync(path).isFile()).sort();
}

export function marked(paths, quick = false) {
  const hash = createHash("sha256");
  for (const path of paths) {
    const { size, mtimeMs } = statSync(path);
    hash.update(path).update(quick ? `${size} ${mtimeMs}` : readFileSync(path));
  }
  return hash.digest("hex").slice(0, 16);
}

export function keysOf(lab) {
  const tools = names => marked(names.map(name => join(HERE, name)));
  return {
    chromium: `${tools(["react.js", "chromium.mjs", "copy.mjs", "../css-measure.mjs"])} ${createHash("sha256").update(paletteOf()).digest("hex").slice(0, 16)}`,
    liquid: `${marked(files(lab), true)} ${tools(["peel.mjs", "causes.mjs", "liquid.mjs", "../css-pages.mjs"])}`,
  };
}

function real(path) {
  return existsSync(path) ? realpathSync.native(path) : join(real(dirname(path)), basename(path));
}

const holds = (outer, inner) => {
  const way = relative(outer, inner);
  return way !== ".." && !way.startsWith(`..${sep}`);
};

export function pagesOf(folders, out, { side, only, unseen }) {
  if (!Number.isSafeInteger(Number(side)) || Number(side) < 1) throw new Error(`--side needs a whole number above 0, not ${side}`);
  const all = folders.flatMap(folder => readdirSync(folder).filter(name => existsSync(join(folder, name, "ui.tsx"))).map(page => ({ page, folder: resolve(folder, page) })));
  const named = only?.split(",");
  const unknown = (named ?? []).filter(name => !all.some(({ page }) => page === name));
  if (unknown.length > 0) throw new Error(`no App is named ${unknown.join(", ")}`);
  const wanted = all.filter(({ page }) => !named || named.includes(page));
  const taken = new Set();
  for (const { page, folder } of wanted) {
    for (const name of [page, `${page}${PEELED}`].map(name => name.toLowerCase())) {
      if (taken.has(name)) throw new Error(`two Apps would share the output of ${page}`);
      taken.add(name);
    }
    for (const made of MADE.map(name => real(join(out, name)))) {
      if (holds(made, real(folder)) || holds(real(folder), made)) throw new Error(`the output in ${out} would overwrite the App ${page}`);
    }
  }
  const chosen = wanted.filter(({ page }) => unseen || !isUnseen(page)).sort((a, b) => a.page < b.page ? -1 : 1);
  return { chosen, closed: wanted.length - chosen.length };
}
