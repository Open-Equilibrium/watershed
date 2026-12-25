import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { parseArgs } from "node:util";
import { causesOf } from "./css-pages/causes.mjs";
import { browserOf, record, SHOTS, stageOf } from "./css-pages/chromium.mjs";
import { copied } from "./css-pages/copy.mjs";
import { pagesOf } from "./css-pages/inputs.mjs";
import { Liquid } from "./css-pages/liquid.mjs";
import { webkitStage } from "./css-pages/webkit.mjs";

const { values: asked, positionals } = parseArgs({
  allowPositionals: true,
  options: { out: { type: "string" }, side: { type: "string", default: "4" }, only: { type: "string" }, program: { type: "string" }, mode: { type: "string", default: "zoom" }, step: { type: "string", default: "record" } },
});
const out = resolve(asked.out);
const { chosen } = pagesOf(positionals, out, { ...asked, unseen: true });
const over = ([ax, ay, aw, ah], [bx, by, bw, bh]) => ax < bx + bw && bx < ax + aw && ay < by + bh && by < ay + ah;
const left = [...chosen];
const browser = await browserOf("reference"), gpu = asked.step === "judge" ? await browserOf("gpu") : null;
mkdirSync(join(out, "results"), { recursive: true });

async function recordOne({ page, folder }, stages) {
  const work = join(out, "work", page);
  const seen = join(out, asked.mode, page, "done");
  if (existsSync(seen)) return "kept";
  copied(folder, work);
  const want = join(out, "chromium", page);
  if (!existsSync(join(want, "done"))) {
    const { faults } = await record(stages.chromium, work, want);
    if (faults) return `Chromium: ${faults.join("; ")}`;
    writeFileSync(join(want, "done"), "");
  }
  const { faults } = await record(stages.webkit, work, join(out, asked.mode, page));
  if (faults) return `WebKit: ${faults.join("; ")}`;
  writeFileSync(seen, "");
  return "recorded";
}

async function judgeOne({ page }, stages, liquid) {
  const held = join(out, "results", `${page}.${asked.mode}.json`);
  if (existsSync(held)) return JSON.parse(readFileSync(held, "utf8")).state;
  const [want, got] = ["chromium", asked.mode].map(name => join(out, name, page));
  if (!existsSync(join(got, "done"))) return "not recorded";
  const shots = {};
  for (const shot of SHOTS) {
    const result = await liquid.judge({ shot, want: join(want, shot), got: join(got, shot) });
    if (!result.spots) return `failed: ${JSON.stringify(result).slice(0, 300)}`;
    const boxes = result.boxes.length > 0 || result.elements[0] !== result.elements[1];
    if (!boxes && result.spots.length > 0) {
      const other = join(want, "gpu");
      if (!existsSync(join(other, `${shot}.0.png`))) await record(stages.gpu, join(out, "work", page), other, { shots: [shot] });
      const own = await liquid.judge({ shot, want: join(want, shot), got: join(other, shot) });
      result.spots = result.spots.filter(spot => !own.spots.some(({ kind, where, by }) => kind === spot.kind && over(where, spot.where) && Math.abs(spot.by) <= Math.abs(by) * 1.25));
    }
    result.state = boxes ? "boxes" : result.spots.length > 0 ? "pixels" : "same";
    result.causes = result.state === "same" ? [] : causesOf(result, join(want, shot));
    shots[shot] = result;
  }
  const state = ["boxes", "pixels", "same"].find(one => SHOTS.some(shot => shots[shot].state === one));
  writeFileSync(held, JSON.stringify({ page, state, shots }));
  return state;
}

const counts = {};
const start = Date.now();
await Promise.all(Array.from({ length: Number(asked.side) }, async () => {
  const open = async () => asked.step === "judge" ? { gpu: await stageOf(gpu) } : { chromium: await stageOf(browser), webkit: await webkitStage(asked.program, asked.mode, browser.browser) };
  let stages = await open();
  const liquid = asked.step === "judge" ? new Liquid() : null;
  while (left.length > 0) {
    const next = left.shift();
    let state;
    try {
      state = await (asked.step === "judge" ? judgeOne(next, stages, liquid) : recordOne(next, stages));
    } catch (error) {
      state = `failed: ${error.message}`;
      stages.webkit?.stop();
      stages = await open();
    }
    if (!/^(kept|recorded|same|pixels|boxes)$/.test(state)) console.log(`${next.page}: ${state}`);
    const name = state.split(":")[0];
    counts[name] = (counts[name] ?? 0) + 1;
  }
  stages.webkit?.stop();
  liquid?.stop();
}));
await browser.browser.close();
await gpu?.browser.close();
console.log(JSON.stringify(counts), `${((Date.now() - start) / 1000).toFixed(0)} s`);
process.exit(0);
