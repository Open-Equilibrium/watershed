import { appendFileSync } from "node:fs";
import { loadavg } from "node:os";
import { apps, keyed, spent, spread, start, wait } from "./drive.mjs";

const [what, out, runs = "6"] = process.argv.slice(2);
const TEN = ["dashboard", "form", "dashboard", "form", "dashboard", "form", "dashboard", "form", "dashboard", "form"];
const keep = (name, sealed, value) => {
  const line = JSON.stringify({ name, sealed, load: Math.round(loadavg()[0]), value });
  appendFileSync(out, `${line}\n`);
  console.log(line);
};
const both = async (run, order = [false, true]) => { for (const sealed of order) await run(sealed); };
const boxOf = async (trial, app = 0) => (await trial.state()).boxes[app];
const until = async (test, ms = 10_000) => { for (let left = ms; left > 0; left -= 50) { if (await test()) return; await wait(50); } throw new Error("never"); };

async function opened(trial, sealed, names) {
  await trial.native("watch", { region: [170, 205, 760, 600] });
  const shown = await trial.act("open", { apps: apps(...names), sealed });
  await wait(1800);
  const moments = await trial.native("watched");
  return { shown: Math.max(...shown), first: moments[1] ?? null, seen: moments.at(-1) };
}

async function open() {
  for (let run = 0; run < Number(runs); run++) await both(async sealed => {
    for (const count of [1, 5, 10]) {
      const trial = await start({ env: { TRIAL_STILL: "1" } });
      const names = count === 1 ? ["form"] : TEN.slice(1, count + 1).concat(count === 10 ? ["dashboard"] : []).slice(0, count);
      for (const name of ["cold", "warm", "warm"]) {
        keep(`open ${count} ${name}`, sealed, await opened(trial, sealed, names));
        await trial.act("close");
        await wait(1200);
      }
      await trial.stop();
    }
  });
}

async function latency() {
  for (let run = 0; run < Number(runs); run++) await both(async sealed => {
    const trial = await start();
    await trial.act("open", { apps: apps("dashboard"), sealed });
    await wait(1500);
    const [x, y, , high] = await boxOf(trial);
    const to = Math.max(0, y + high - 700);
    await trial.act("scroll", { to });
    await wait(600);
    const top = y - to;
    const buttons = await find(trial, sealed, top);
    const clicks = [];
    for (let at = 0; at < 24; at++) {
      const [bx, by] = buttons[at % buttons.length];
      await trial.post("move", { x: bx, y: by });
      await wait(250);
      clicks.push(await trial.native("probe", { region: [x + 60, by + 62, 300, 60], events: [{ kind: "down", x: bx, y: by }, { kind: "up", x: bx, y: by }] }));
      await wait(150);
    }
    keep("click to picture", sealed, spread(clicks));
    await trial.act("close");
    await trial.act("open", { apps: apps("quiet"), sealed });
    await wait(1200);
    const [fx, fy] = await boxOf(trial);
    await trial.click(fx + 100, fy + 95);
    await wait(500);
    const keys = [];
    for (let at = 0; at < 30; at++) {
      const events = [{ kind: "keydown", ...keyed("abcdefgh"[at % 8]) }];
      keys.push(await trial.native("probe", { region: [fx + 24, fy + 80, 330, 30], events }));
      await trial.post("keyup", keyed("abcdefgh"[at % 8]));
      await wait(130);
    }
    keep("key to picture", sealed, spread(keys));
    await trial.stop();
  }, [true, false]);
}

async function find(trial, sealed, top) {
  if (!sealed) return globalThis.places;
  const text = await trial.run("return JSON.stringify([...document.querySelectorAll('.tools button')].slice(1, 4).map(one => one.getBoundingClientRect()).map(({ left, top, width, height }) => [left + width / 2, top + height / 2]))");
  const [x] = await boxOf(trial);
  return globalThis.places = JSON.parse(text).map(([bx, by]) => [x + bx, top + by]);
}

const gaps = (moments, ms) => {
  const inside = moments.filter(at => at > 300 && at < ms);
  const between = inside.slice(1).map((at, index) => at - inside[index]);
  return { rate: Math.round((inside.length - 1) / ((inside.at(-1) - inside[0]) / 1000) * 10) / 10, dropped: between.reduce((sum, gap) => sum + Math.max(0, Math.round(gap / 16.667) - 1), 0), worst: Math.round(Math.max(...between)), gaps: spread(between) };
};

async function pictures() {
  const MS = 6000;
  for (let run = 0; run < Number(runs); run++) await both(async sealed => {
    for (const name of ["game", "motion"]) {
      const trial = await start();
      await trial.act("open", { apps: apps(name), sealed });
      await wait(2500);
      const [x, y] = await boxOf(trial);
      await trial.native("watch", { region: name === "game" ? [x + 60, y + 60, 420, 280] : [x, y, 760, 300] });
      await wait(MS);
      keep(`pictures ${name}`, sealed, gaps(await trial.native("watched"), MS));
      keep(`use ${name}`, sealed, await spent(trial, 8000));
      await trial.stop();
    }
    const trial = await start();
    await trial.act("open", { apps: apps(...TEN), sealed });
    await wait(3000);
    const { most } = await trial.state();
    for (const speed of [600, 2400]) {
      const to = Math.min(most, speed * 4);
      const way = to / speed * 1000;
      await trial.native("watch", { region: [170, 60, 760, 800] });
      await trial.act("scroll", { to, ms: Math.round(way) });
      keep(`scroll ten ${speed}`, sealed, gaps(await trial.native("watched"), way));
      await wait(500);
      await trial.act("scroll", { to: 0 });
      await wait(700);
    }
    await trial.stop();
  });
}

async function rest() {
  for (let run = 0; run < Number(runs); run++) await both(async sealed => {
    for (const count of [0, 1, 5, 10]) {
      const trial = await start();
      if (count > 0) await trial.act("open", { apps: apps(...["form", ...TEN].slice(0, count)), sealed });
      await wait(4000);
      keep(`rest ${count}`, sealed, await spent(trial, 10_000));
      await trial.stop();
    }
  });
}

async function border() {
  await both(async sealed => {
    const trial = await start();
    const steps = {
      dashboard: async ([x, y]) => trial.click(...(await find(trial, sealed, y))[1]),
      form: async ([x, y]) => { await trial.click(x + 100, y + 95); await wait(300); await trial.type("a"); },
      big: async ([x, y]) => trial.click(x + 40, y + 10),
      game: async () => wait(1000),
    };
    for (const [name, step] of Object.entries(steps)) {
      await trial.act("open", { apps: apps(name), sealed });
      await wait(2000);
      const before = (await trial.state()).sent[0];
      await step(await boxOf(trial));
      await wait(700);
      const after = (await trial.state()).sent[0].slice(before.length);
      keep(`border ${name}`, sealed, { opening: before.slice(0, 6), step: spread(after), list: after.slice(0, 8) });
      if (name === "big") {
        const [x, y] = await boxOf(trial);
        const times = [];
        for (let at = 0; at < 10; at++) {
          times.push(await trial.native("probe", { limit: 5, region: [x, y + 60, 700, 300], events: [{ kind: "down", x: x + 40, y: y + 10 }, { kind: "up", x: x + 40, y: y + 10 }] }));
          await wait(500);
        }
        keep("big update to picture", sealed, spread(times));
      }
      await trial.act("close");
      await wait(500);
    }
    if (sealed) {
      await trial.act("open", { apps: apps("form"), sealed });
      await wait(1000);
      keep("one megabyte", sealed, await trial.act("megabyte"));
    }
    await trial.stop();
  }, [true, false]);
}

await { open, latency, pictures, rest, border }[what]();
process.exit(0);
