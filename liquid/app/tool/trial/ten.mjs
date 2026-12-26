import { appendFileSync } from "node:fs";
import { loadavg } from "node:os";
import { apps, spent, spread, start, wait } from "./drive.mjs";

const [out, runs = "5", counts = "1,3,10,30", only = ""] = process.argv.slice(2);
const ALL = { TRIAL_COVERS: "0", TRIAL_LIMIT: "99", TRIAL_SPARES: "0", TRIAL_NEAR: "1000000" };
export const WAYS = {
  own: null,
  report: {},
  before: { ...ALL, TRIAL_TICKS: "1" },
  quiet: ALL,
  few: {},
  still: { TRIAL_COVERS: "1" },
  bare: { TRIAL_LIMIT: "1", TRIAL_SPARES: "0" },
  ready: { TRIAL_LIMIT: "1", TRIAL_SPARES: "1" },
  shared: { ...ALL, LIQUID_TRIAL_WALLS: "shared" },
};
const names = only ? only.split(",") : Object.keys(WAYS);
const keep = (name, way, value) => {
  const line = JSON.stringify({ name, way, load: Math.round(loadavg()[0]), value });
  appendFileSync(out, `${line}\n`);
  console.log(line);
};
export const gaps = (moments, ms) => {
  const inside = moments.filter(at => at > 300 && at < ms);
  const between = inside.slice(1).map((at, index) => at - inside[index]);
  return { rate: Math.round((inside.length - 1) / ((inside.at(-1) - inside[0]) / 1000) * 10) / 10, dropped: between.reduce((sum, gap) => sum + Math.max(0, Math.round(gap / 16.667) - 1), 0), worst: Math.round(Math.max(...between)) };
};
export async function settled(trial, ms = 40_000) {
  for (let left = ms; left > 0; left -= 100) {
    const { live, known } = await trial.state();
    if (!known || live.every(one => one === null) || known.every(Boolean)) return wait(1500);
    await wait(100);
  }
  throw new Error("never settled");
}

if (process.argv[1].endsWith("ten.mjs")) {
  for (let run = 0; run < Number(runs); run++) for (const count of counts.split(",").map(Number)) for (const way of names) {
    const open = async () => {
      const trial = await start({ env: WAYS[way] ?? {} });
      const shown = await trial.act("open", { apps: apps(...Array.from({ length: count }, (_, at) => at % 2 ? "form" : "dashboard")), sealed: way !== "own" });
      await settled(trial);
      return [trial, shown];
    };
    const memory = async (trial, name) => {
      const used = await spent(trial, 8000);
      const { live } = await trial.state();
      keep(`${name} ${count}`, way, { ...used, live: live?.filter(Boolean).length ?? count });
    };
    const [trial, shown] = await open();
    keep(`shown ${count}`, way, { first: Math.max(...shown.slice(0, 2)), all: Math.max(...shown) });
    await wait(3000);
    await memory(trial, "rest");
    const { most } = await trial.state();
    if (count >= 10) {
      await trial.act("scroll", { to: most, ms: 6000 });
      await wait(3000);
      await memory(trial, "after a trip");
      await trial.stop();
      const [next] = await open();
      for (const pass of ["first", "second"]) for (const speed of [600, 2400]) {
        const to = Math.min(most, speed * 4);
        const ms = to / speed * 1000;
        await next.native("watch", { region: [170, 60, 760, 800] });
        await next.act("scroll", { to, ms: Math.round(ms) });
        keep(`scroll ${count} at ${speed}, ${pass}`, way, gaps(await next.native("watched"), ms));
        await wait(1000);
        await next.act("scroll", { to: 0 });
        await wait(1000);
      }
      const { wakes } = await next.state();
      if (wakes?.length) keep(`wake ${count}`, way, spread(wakes));
      await next.stop();
    } else await trial.stop();
  }
  process.exit(0);
}
