import { createHash } from "node:crypto";
import { existsSync, mkdirSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { parseArgs } from "node:util";
import { causesOf, flatOf } from "./css-pages/causes.mjs";
import { browserOf, record, SHOTS, stageOf, themeOf } from "./css-pages/chromium.mjs";
import { copied } from "./css-pages/copy.mjs";
import { checked, LAB, Liquid } from "./css-pages/liquid.mjs";
import { peeled } from "./css-pages/peel.mjs";
import { ranked, report, summary } from "./css-pages/report.mjs";

const { values: asked, positionals } = parseArgs({
  allowPositionals: true,
  options: { out: { type: "string" }, side: { type: "string", default: "5" }, only: { type: "string" }, unseen: { type: "boolean", default: false }, again: { type: "boolean", default: false }, record: { type: "boolean", default: false } },
});
if (positionals.length === 0 || !asked.out) {
  console.error("usage: css-pages.mjs <folder of Apps>... --out <folder> [--side 5] [--only a001,a002] [--unseen] [--again] [--record]");
  process.exit(2);
}
const out = resolve(asked.out);
const HERE = import.meta.dirname;
const VARIES = 1.25;
const isUnseen = page => Number(page.match(/\d+$/)?.[0] ?? 1) % 3 === 0;

function files(folder) {
  return readdirSync(folder, { recursive: true }).map(name => join(folder, name)).filter(path => statSync(path).isFile()).sort();
}
function marked(paths, quick = false) {
  const hash = createHash("sha256");
  for (const path of paths) {
    const { size, mtimeMs } = statSync(path);
    hash.update(path).update(quick ? `${size} ${mtimeMs}` : readFileSync(path));
  }
  return hash.digest("hex").slice(0, 16);
}

const all = positionals.flatMap(folder => readdirSync(folder).filter(name => existsSync(join(folder, name, "ui.tsx"))).map(page => ({ page, folder: resolve(folder, page) })));
const only = asked.only?.split(",");
const wanted = all.filter(({ page }) => !only || only.includes(page));
const chosen = wanted.filter(({ page }) => asked.unseen || !isUnseen(page)).sort((a, b) => a.page < b.page ? -1 : 1);
if (wanted.length > chosen.length) console.log(`${wanted.length - chosen.length} pages stay unseen`);

const tools = { chromium: marked(["react.js", "chromium.mjs", "copy.mjs", "../css-measure.mjs"].map(name => join(HERE, "css-pages", name))), liquid: `${marked(files(LAB), true)} ${marked(["peel.mjs"].map(name => join(HERE, "css-pages", name)))}` };
const themes = { light: themeOf("light"), dark: themeOf("dark") };
const kept = (path, key) => {
  if (asked.again || !existsSync(path)) return null;
  const held = JSON.parse(readFileSync(path, "utf8"));
  return held.key === key ? held : null;
};

const over = ([ax, ay, aw, ah], [bx, by, bw, bh]) => ax < bx + bw && bx < ax + aw && ay < by + bh && by < ay + ah;

async function besideFlat(result, shot, work, reference, stage) {
  const flat = join(reference, "flat");
  if (!existsSync(join(flat, `${shot}.txt`))) await record(stage, work, flat, { shots: [shot], pictures: false });
  result.flat = flatOf(result.boxes, join(flat, `${shot}.txt`));
}

async function beyondChromium(result, shot, work, reference, stage, liquid) {
  const other = join(reference, "gpu");
  if (!existsSync(join(other, `${shot}.0.png`))) await record(stage, work, other, { shots: [shot] });
  const own = await liquid.judge({ shot, want: join(reference, shot), got: join(other, shot) });
  if (!own.spots) throw new Error(`Chromium's own variation: ${JSON.stringify(own)}`);
  const varies = spot => own.spots.some(({ kind, where, by }) => kind === spot.kind && over(where, spot.where) && Math.abs(spot.by) <= Math.abs(by) * VARIES);
  result.own = result.spots.filter(varies).length;
  result.spots = result.spots.filter(spot => !varies(spot));
}

function stateOf(result) {
  if (result.refused) return "refused";
  if (result.failed) return "failed";
  if (result.boxes.length > 0 || result.elements[0] !== result.elements[1]) return "boxes";
  return result.spots.length > 0 ? "pixels" : "same";
}

async function recorded(stage, work, reference, key) {
  const seen = join(reference, "key.json");
  if (!kept(seen, key)) {
    rmSync(reference, { recursive: true, force: true });
    const { faults } = await record(stage, work, reference);
    writeFileSync(seen, JSON.stringify({ key, faults }));
  }
  return JSON.parse(readFileSync(seen, "utf8")).faults;
}

async function compared(work, reference, drawn, { gpu, flat }, liquid) {
  rmSync(drawn, { recursive: true, force: true });
  const shots = {};
  for (const shot of SHOTS) {
    const result = await liquid.judge({ shot, app: work, want: join(reference, shot), out: join(drawn, shot) });
    if (result.look) {
      for (const [name, value] of Object.entries(themes[shot.split("-")[1]])) {
        if (result.look[name] !== `${value}ff`) throw new Error(`the ${name} colour differs between the two sides`);
      }
      delete result.look;
    }
    if (stateOf(result) === "pixels") await beyondChromium(result, shot, work, reference, gpu, liquid);
    result.state = stateOf(result);
    if (result.state === "boxes") await besideFlat(result, shot, work, reference, flat);
    result.causes = result.state === "same" ? [] : causesOf(result, join(reference, shot));
    shots[shot] = result;
  }
  return shots;
}

const worst = shots => ["refused", "failed", "boxes", "pixels", "same"].find(state => SHOTS.some(shot => shots[shot].state === state));

async function judged({ page, folder }, stages, liquid) {
  const own = marked(files(folder).filter(path => !path.endsWith(".md")));
  const at = (from, part = "") => join(out, from, `${page}${part}`);
  const held = at("results", ".json"), chromiumKey = `${own} ${tools.chromium}`, key = `${chromiumKey} ${tools.liquid}`;
  const done = !asked.record && kept(held, key);
  if (done) return done;
  copied(folder, at("work"));
  const faults = await recorded(stages.reference, at("work"), at("chromium"), chromiumKey);
  if (asked.record) return null;
  if (faults) return { key, page, state: "page fault", fault: faults.join("; ") };
  if (await checked(at("work")) === null) {
    const shots = await compared(at("work"), at("chromium"), at("liquid"), stages, liquid);
    return { key, page, state: worst(shots), reasons: [], shots };
  }
  copied(folder, at("work", "-peeled"));
  const { reasons, clean, stuck } = await peeled(at("work", "-peeled"), checked);
  const refused = { key, page, state: "refused", reasons, stuck };
  if (!clean) return refused;
  const less = await recorded(stages.reference, at("work", "-peeled"), at("chromium", "-peeled"), `${chromiumKey} ${tools.liquid}`);
  if (less) return { ...refused, stuck: `without what is refused: ${less.join("; ")}` };
  return { ...refused, shots: await compared(at("work", "-peeled"), at("chromium", "-peeled"), at("liquid", "-peeled"), stages, liquid) };
}

mkdirSync(join(out, "results"), { recursive: true });
const start = Date.now();
const browsers = Object.fromEntries(await Promise.all(["reference", "gpu", "flat"].map(async engine => [engine, await browserOf(engine)])));
tools.chromium += ` ${browsers.reference.browser.version()} ${Intl.DateTimeFormat().resolvedOptions().timeZone}`;
const left = [...chosen];
const results = [];
let fresh = 0;
await Promise.all(Array.from({ length: Math.min(Number(asked.side), left.length) }, async () => {
  const stages = {}, liquid = new Liquid();
  for (const engine in browsers) stages[engine] = await stageOf(browsers[engine]);
  while (left.length > 0) {
    const next = left.shift();
    const before = Date.now();
    const result = await judged(next, stages, liquid);
    if (asked.record) continue;
    if (!result.took) {
      fresh++;
      result.took = Date.now() - before;
      writeFileSync(join(out, "results", `${next.page}.json`), JSON.stringify(result));
    }
    results.push(result);
  }
  liquid.stop();
}));
await Promise.all(Object.values(browsers).map(({ browser }) => browser.close()));
if (asked.record) {
  console.log(`${chosen.length} pages recorded with Chromium ${tools.chromium.split(" ")[1]}`);
  process.exit(0);
}
results.sort((a, b) => a.page < b.page ? -1 : 1);
const seconds = (Date.now() - start) / 1000;
const took = `${fresh} pages in ${seconds.toFixed(1)} s, ${asked.side} side by side${fresh ? `; 1,000 pages: ${Math.round(seconds / fresh * 1000 / 60)} minutes` : ""}`;
report(out, results, took);
console.log(`${summary(results)}\n${took}\n`);
for (const { name, pages } of ranked(results).slice(0, 40)) console.log(`${String(pages.size).padStart(4)}  ${name}`);
process.exit(0);
