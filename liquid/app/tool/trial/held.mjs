import { mkdirSync } from "node:fs";
import { join } from "node:path";
import { apps, spread, start, wait } from "./drive.mjs";
import { settled } from "./ten.mjs";

const [out, ...only] = process.argv.slice(2);
mkdirSync(out, { recursive: true });
const say = (name, value) => console.log(JSON.stringify({ name, value }));
const inside = (trial, code, app = 0) => trial.run(`return JSON.stringify((() => { ${code} })() ?? null)`, app).then(JSON.parse);
const until = async (test, ms = 30_000) => { const since = performance.now(); while (performance.now() - since < ms) { if (await test()) return Math.round(performance.now() - since); await wait(10); } throw new Error("never"); };
const live = (trial, app, on) => until(async () => (await trial.state()).live[app] === on);
const open = async (trial, ...names) => { await trial.act("open", { apps: apps(...names), sealed: true }); await settled(trial); };
const away = async trial => { const { most } = await trial.state(); await trial.act("scroll", { to: most }); say("let go after ms", await live(trial, 0, false).catch(async () => { throw new Error(`never ${JSON.stringify(await trial.state())}`); })); await wait(500); };
const home = async trial => { await trial.act("scroll", { to: 0 }); const took = await live(trial, 0, true); await wait(700); return took; };
const FIVE = ["dashboard", "form", "dashboard", "form", "dashboard"];

const CHECKS = {
  async state(trial) {
    await open(trial, "form", ...FIVE);
    const [[x, y]] = (await trial.state()).boxes;
    await trial.click(x + 100, y + 100);
    await wait(300);
    await trial.type("mira");
    await wait(300);
    const read = "const all = [...document.querySelectorAll('input,select,textarea')]; return [all.map(one => one.type === 'checkbox' ? one.checked : one.value), document.activeElement?.localName, document.activeElement?.selectionStart]";
    await inside(trial, "const box = document.querySelector('[type=checkbox]'); box.click(); const text = document.querySelector('textarea'); text.style.height = '140px'; document.querySelector('input').setSelectionRange(2, 2)");
    await wait(300);
    const before = await inside(trial, read);
    const { most } = await trial.state();
    await trial.act("scroll", { to: most });
    await wait(2000);
    say("App with the keyboard stays live", (await trial.state()).live[0]);
    await trial.type("x");
    await wait(300);
    await trial.act("scroll", { to: 0 });
    await wait(1000);
    say("typed while out of sight", await inside(trial, read));
    await trial.act("focus", { at: "after" });
    await wait(300);
    await away(trial);
    const took = await home(trial);
    say("form", { before, after: await inside(trial, read), took });
    await trial.shot(join(out, "state.png"));
  },
  async scrolled(trial) {
    await open(trial, "list", ...FIVE);
    await inside(trial, "document.querySelector('ol').scrollTop = 333");
    await wait(300);
    await away(trial);
    await home(trial);
    say("inner scroll place", await inside(trial, "return document.querySelector('ol').scrollTop"));
  },
  async motion(trial) {
    for (const name of ["motion", "game"]) {
      await open(trial, name, ...FIVE);
      const read = "return [document.getAnimations()[0]?.currentTime, document.getAnimations().length, document.getAnimations()[0]?.playState]";
      await wait(500);
      const before = await inside(trial, read);
      await away(trial);
      await wait(1000);
      await home(trial);
      say(name, { before, after: await inside(trial, read) });
      await trial.shot(join(out, `${name}.png`));
      await trial.act("close");
      await wait(500);
    }
  },
  async click(trial) {
    await open(trial, "dashboard", "form", "dashboard", "form", "dashboard");
    const at = await inside(trial, "const { left, top, width, height } = [...document.querySelectorAll('.tools button')][2].getBoundingClientRect(); return [left + width / 2, top + height / 2, document.querySelectorAll('tbody tr').length]");
    const { most } = await trial.state();
    for (const pause of [30, 60, 100, 150]) {
      await trial.act("focus", { at: "after" });
      await trial.act("scroll", { to: most });
      await live(trial, 0, false);
      await wait(800);
      await trial.click(60, 400);
      await trial.act("scroll", { to: 0 });
      await wait(pause);
      const { live: [was], boxes: [[x, y]] } = await trial.state();
      await trial.click(x + at[0], y + at[1]);
      await wait(1500);
      say(`click ${pause} ms after the stop`, { liveAtClick: was, rows: await inside(trial, "return [document.querySelectorAll('tbody tr').length, document.querySelector('.tools [aria-pressed=true]')?.textContent]"), before: at[2] });
    }
  },
  async dark(trial) {
    await open(trial, ...FIVE, ...FIVE);
    await trial.act("dark", { on: true });
    await wait(60);
    say("dark, all ten drawn again after ms", await until(async () => (await trial.state()).known.every(Boolean), 20_000));
    const { most } = await trial.state();
    await trial.act("scroll", { to: most / 2, ms: 1200 });
    await trial.shot(join(out, "dark-moving.png"));
  },
  async wakes(trial) {
    await open(trial, ...FIVE, ...FIVE);
    const { most } = await trial.state();
    const times = [];
    for (let at = 0; at < 24; at++) {
      const to = (at * 5) % 11 / 10 * most;
      await trial.act("scroll", { to });
      const since = performance.now();
      const gone = async () => { const { live: on, stills, boxes, moving } = await trial.state(); return !moving && boxes.every(([, y, , h], app) => y > 900 || y + h < 44 || on[app] && !stills[app]); };
      await until(gone);
      times.push(performance.now() - since);
      await wait(900);
    }
    say("from the jump to live", spread(times));
  },
  async flash(trial) {
    await open(trial, "form", "form", "form", "form", "form", "form");
    for (const [name, to] of [["near", 300], ["far", 2600]]) {
      await trial.act("scroll", { to, ms: 700 });
      for (let at = 0; at < 40; at++) await trial.shot(join(out, `flash-${name}-${String(at).padStart(2, "0")}.png`));
      await wait(1000);
      await trial.shot(join(out, `flash-${name}-end.png`));
    }
  },
};

for (const [name, check] of Object.entries(CHECKS)) {
  if (only.length > 0 && !only.includes(name)) continue;
  const trial = await start({ env: name === "flash" ? { TRIAL_STILL: "1" } : {} });
  await check(trial).catch(error => say(`${name} failed`, error.message));
  await trial.stop();
}
process.exit(0);
