import { mkdirSync } from "node:fs";
import { join } from "node:path";
import { apps, start, wait } from "./drive.mjs";

const [out, ...only] = process.argv.slice(2);
mkdirSync(out, { recursive: true });
const say = (sealed, name, value) => console.log(JSON.stringify({ sealed, name, value }));
const inside = (trial, code) => trial.run(`return JSON.stringify((() => { ${code} })() ?? null)`).then(JSON.parse);
const FIELD = "const at = document.activeElement; return [at?.localName, at?.type, at?.textContent?.slice(0, 20), at?.value]";
const boxOf = async (trial, app = 0) => (await trial.state()).boxes[app];
const picture = (trial, sealed, name) => trial.shot(join(out, `${name}-${sealed ? "page" : "own"}.png`));

const CHECKS = {
  async keys(trial, sealed) {
    await trial.act("open", { apps: apps("form"), sealed });
    await wait(1500);
    await trial.act("focus", { at: "before" });
    await wait(300);
    const way = [];
    for (let at = 0; at < 16; at++) {
      await trial.key("Tab");
      await wait(130);
      const { focus } = await trial.state();
      way.push(sealed ? `${focus} ${JSON.stringify(await inside(trial, FIELD))}` : focus);
      if (at === 1) await picture(trial, sealed, "focus-ring");
      if (focus === "after") break;
    }
    say(sealed, "Tab through", way);
    const back = [];
    for (let at = 0; at < 16; at++) {
      await trial.key("Tab", { with: ["shift"] });
      await wait(130);
      const { focus } = await trial.state();
      back.push(sealed ? `${focus} ${JSON.stringify(await inside(trial, FIELD))}` : focus);
      if (focus === "before") break;
    }
    say(sealed, "Shift Tab back", back);
  },
  async shortcuts(trial, sealed) {
    await trial.act("open", { apps: apps("form"), sealed });
    await wait(1500);
    const [x, y] = await boxOf(trial);
    await trial.click(x + 100, y + 95);
    await wait(400);
    await trial.type("abc");
    await wait(300);
    const field = async () => sealed ? (await inside(trial, FIELD)).at(-1) : "see picture";
    const typed = await field();
    if (sealed) await inside(trial, "document.addEventListener('copy', event => { globalThis.copied = String(getSelection()) || document.activeElement.value; event.preventDefault(); })");
    if (sealed) { await trial.key("a", { with: ["cmd"] }); await trial.key("c", { with: ["cmd"] }); await wait(200); say(sealed, "copied", await inside(trial, "return globalThis.copied")); }
    await trial.key("z", { with: ["cmd"] });
    await wait(300);
    const undone = await field();
    for (const key of ["f", "k"]) await trial.key(key, { with: ["cmd"] });
    await wait(200);
    await trial.key("Escape");
    await wait(300);
    const { shortcuts, focus } = await trial.state();
    say(sealed, "shortcuts", { typed, undone, shortcuts, focus });
    await picture(trial, sealed, "undo");
  },
  async writing(trial, sealed) {
    await trial.act("open", { apps: apps("form"), sealed });
    await wait(1500);
    const [x, y] = await boxOf(trial);
    await trial.click(x + 100, y + 95);
    await wait(400);
    const seen = [];
    for (const text of ["k", "か", "かn", "かん", "かんじ"]) {
      await trial.post("mark", { text });
      await wait(120);
      if (sealed) seen.push((await inside(trial, FIELD)).at(-1));
    }
    await picture(trial, sealed, "japanese-marked");
    await trial.post("insert", { text: "漢字" });
    await wait(250);
    await trial.post("mark", { text: "´" });
    await wait(120);
    await trial.post("insert", { text: "é" });
    await wait(300);
    say(sealed, "Japanese and dead key", { seen, end: sealed ? await inside(trial, FIELD) : "see picture" });
    await picture(trial, sealed, "japanese-done");
  },
  async send(trial, sealed) {
    await trial.act("open", { apps: apps("form"), sealed });
    await wait(1500);
    const [x, y] = await boxOf(trial);
    await trial.click(x + 100, y + 95);
    await wait(300);
    await trial.key("Enter");
    await wait(500);
    await picture(trial, sealed, "form-faults");
    await trial.type("Mia");
    await trial.key("Tab");
    await wait(150);
    for (const letter of "mia@example.org") await trial.key(letter);
    await trial.key("Tab");
    await wait(150);
    await trial.key("c", { type: "C" });
    await wait(300);
    await picture(trial, sealed, "form-select");
    say(sealed, "form", sealed ? await inside(trial, "return [...document.querySelectorAll('input, select, small')].map(one => one.value ?? one.textContent)") : "see picture");
  },
  async select(trial, sealed) {
    await trial.act("open", { apps: apps("dashboard"), sealed });
    await wait(1500);
    const [x, y] = await boxOf(trial);
    await trial.post("move", { x: x + 20, y: y + 30 });
    await trial.post("down", { x: x + 20, y: y + 30 });
    for (let by = 40; by <= 300; by += 40) { await trial.post("drag", { x: x + 20 + by, y: y + 30 + by / 20 }); await wait(30); }
    await trial.post("up", { x: x + 320, y: y + 45 });
    await wait(300);
    await picture(trial, sealed, "selected");
    say(sealed, "selected text", sealed ? await inside(trial, "return getSelection().toString().slice(0, 80)") : "see picture");
    await trial.post("rightdown", { x: x + 60, y: y + 30 });
    await trial.post("rightup", { x: x + 60, y: y + 30 });
    await wait(500);
    say(sealed, "context menu", await trial.native("responder"));
  },
  async scrolling(trial, sealed) {
    await trial.act("open", { apps: apps("form", "list", "game"), sealed });
    await wait(2500);
    const wheel = async (x, y, dy, times) => { for (let at = 0; at < times; at++) { await trial.post("wheel", { x, y, dy }); await wait(40); } await wait(300); };
    const [x, y] = await boxOf(trial);
    await wheel(x + 100, y + 60, -40, 5);
    const one = (await trial.state()).scroll;
    await trial.act("scroll", { to: 0 });
    await wait(200);
    await trial.post("pinch", { x: x + 100, y: y + 60, dy: -40 });
    await wait(300);
    const pinched = (await trial.state()).scroll;
    say(sealed, "wheel over an App", { page: one, pinched });
    const [bx, by] = await boxOf(trial, 1);
    await trial.act("scroll", { to: by - 200 });
    await wait(500);
    const before = (await trial.state()).scroll;
    await wheel(bx + 200, 400, -60, 6);
    const middle = (await trial.state()).scroll;
    say(sealed, "wheel over a list that scrolls itself", { before, middle, own: sealed ? await trial.act("run", { app: 1, code: "return JSON.stringify([...document.querySelectorAll('*')].filter(one => one.scrollTop > 0).map(one => [one.className, one.scrollTop, one.scrollHeight - one.clientHeight]))" }) : "see picture" });
    await picture(trial, sealed, "scrolled");
  },
  async over(trial, sealed) {
    await trial.act("open", { apps: apps("dashboard", "game"), sealed });
    await wait(2000);
    await trial.act("scroll", { to: 260 });
    await wait(400);
    await picture(trial, sealed, "clipped");
    await trial.click(262, 21);
    await wait(500);
    await picture(trial, sealed, "menu");
    await trial.click(262, 140);
    await wait(400);
    await trial.act("dialog");
    await wait(600);
    await picture(trial, sealed, "dialog");
    const before = sealed ? await inside(trial, "return document.activeElement.localName") : null;
    await trial.click(550, 300);
    await wait(400);
    say(sealed, "press on the dialog", { shortcuts: (await trial.state()).shortcuts, before });
  },
  async moves(trial, sealed) {
    await trial.act("open", { apps: apps("moves", "game"), sealed });
    await wait(1800);
    const [x, y] = await boxOf(trial);
    const kept = async () => sealed ? inside(trial, "return [document.activeElement.localName, [...document.querySelectorAll('input')].map(one => one.value), [...document.querySelectorAll('ol')].map(one => one.scrollTop)]") : "see picture";
    await trial.click(x + 50, y + 22);
    await wait(400);
    await trial.click(x + 60, y + 95);
    await wait(300);
    await trial.type("ab");
    for (let at = 0; at < 3; at++) await trial.post("wheel", { x: x + 280, y: y + 110, dy: -30 });
    await wait(500);
    await picture(trial, sealed, "moves-before");
    say(sealed, "before the turn", await kept());
    await trial.click(x + 60, y + 55);
    await wait(600);
    await picture(trial, sealed, "moves-after");
    say(sealed, "after the turn", await kept());
    await trial.click(x + 150, y + 22);
    await wait(500);
    await picture(trial, sealed, "moves-dialog");
    await trial.key("Escape");
    await wait(500);
    await picture(trial, sealed, "moves-closed");
    say(sealed, "Escape", { shortcuts: (await trial.state()).shortcuts, open: sealed ? await inside(trial, "return document.querySelector('dialog').open") : "see picture" });
  },
  async looks(trial, sealed) {
    for (const name of ["dashboard", "form", "game"]) {
      await trial.act("open", { apps: apps(name), sealed });
      await wait(2200);
      await picture(trial, sealed, `${name}-light`);
      await trial.act("dark", { on: true });
      await wait(700);
      await picture(trial, sealed, `${name}-dark`);
      await trial.act("dark", { on: false });
      await trial.act("size", { to: 1.4 });
      await wait(700);
      await picture(trial, sealed, `${name}-large-text`);
      await trial.act("size", { to: 1 });
      await trial.act("close");
      await trial.act("open", { apps: apps(name), sealed, full: true });
      await wait(2200);
      await picture(trial, sealed, `${name}-full`);
      await trial.act("close");
      await wait(400);
    }
  },
  async spoken(trial, sealed) {
    await trial.act("open", { apps: apps("form"), sealed });
    await wait(1500);
    await trial.act("semantics");
    await wait(1500);
    say(sealed, "semantics of Flutter", await trial.act("semantics"));
    say(sealed, "views", await trial.native("views"));
  },
};

for (const [name, check] of Object.entries(CHECKS)) {
  if (only.length > 0 && !only.includes(name)) continue;
  for (const sealed of [false, true]) {
    const trial = await start();
    try {
      await check(trial, sealed);
    } catch (error) {
      say(sealed, `${name} failed`, error.message.slice(0, 400));
    }
    await trial.stop();
  }
}
process.exit(0);
