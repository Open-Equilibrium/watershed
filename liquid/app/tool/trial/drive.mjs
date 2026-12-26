import { spawn, execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync } from "node:fs";
import { join, resolve } from "node:path";
import { createInterface } from "node:readline";

const LAB = process.env.TRIAL_LAB;
const APPS = resolve(import.meta.dirname);
export const wait = ms => new Promise(done => setTimeout(done, ms));
export const apps = (...names) => names.map(name => name.includes("/") ? name : join(APPS, name));

export async function start({ env = {}, size = [1100, 900] } = {}) {
  mkdirSync(join(LAB, "homes"), { recursive: true });
  const home = mkdtempSync(join(LAB, "homes/h"));
  const program = join(LAB, "Trial.app/Contents/MacOS/Liquid");
  const child = spawn(program, ["trial"], {
    env: { PATH: process.env.PATH, TMPDIR: process.env.TMPDIR, HOME: home, CFFIXED_USER_HOME: home, LIQUID_TRIAL: "1", APP_LAB: join(LAB, "app_lab"), APP_WORKER: join(LAB, "Trial.app/Contents/MacOS/liquid-app-worker"), ...env },
    stdio: ["pipe", "pipe", "pipe"],
  });
  process.on("exit", () => child.kill("SIGKILL"));
  const said = [];
  createInterface({ input: child.stderr }).on("line", line => said.push(line));
  const lines = createInterface({ input: child.stdout })[Symbol.asyncIterator]();
  const next = async ms => {
    let timer;
    const late = new Promise((_, failed) => { timer = setTimeout(() => failed(new Error(`late\n${said.slice(-5).join("\n")}`)), ms); });
    for (;;) {
      const { value, done } = await Promise.race([lines.next(), late]);
      if (done) throw new Error(`ended\n${said.slice(-8).join("\n")}`);
      if (!value.startsWith("{")) said.push(value);
      if (value.startsWith("{")) { clearTimeout(timer); return JSON.parse(value); }
    }
  };
  await next(30_000);
  const act = async (what, more = {}) => {
    child.stdin.write(`${JSON.stringify({ do: what, ...more })}\n`);
    const { answer, fault } = await next(60_000);
    if (fault) throw new Error(`${what}: ${fault}\n${said.slice(-5).join("\n")}`);
    return answer;
  };
  const native = (call, given = {}) => act("native", { call, with: given });
  const post = (kind, more = {}) => native("post", { kind, ...more });
  const trial = {
    child, said, act, native, post, home,
    size: (...to) => native("size", { size: to }),
    shot: (path, region) => native("shot", { path, ...region ? { region } : {} }),
    click: async (x, y) => { await post("move", { x, y }); await post("down", { x, y }); await post("up", { x, y }); },
    key: async (name, { with: held = [], type } = {}) => {
      for (const kind of ["keydown", "keyup"]) await post(kind, keyed(name, held, type));
    },
    type: async text => { for (const letter of text) await trial.key(letter); },
    state: () => act("state"),
    run: (code, app = 0) => act("run", { code, app }),
    stop: async () => {
      await act("close").catch(() => {});
      child.kill("SIGTERM");
      await wait(300);
      if (child.exitCode === null) child.kill("SIGKILL");
    },
  };
  await trial.size(...size);
  await wait(400);
  return trial;
}

const CODES = { Tab: [48, "\t"], Enter: [36, "\r"], Escape: [53, "\u001b"], " ": [49, " "], Backspace: [51, "\u007f"], ArrowDown: [125, "\uf701"], ArrowUp: [126, "\uf700"], ArrowLeft: [123, "\uf702"], ArrowRight: [124, "\uf703"] };
const LETTERS = "asdfhgzxcv\u0000bqweryt123465=97-80]ou[ip\u0000lj'k;\\,/nm.";
export function keyed(name, held = [], type) {
  const [code, text] = CODES[name] ?? [Math.max(0, LETTERS.indexOf(name.toLowerCase())), type ?? name];
  const sent = held.includes("shift") && name === "Tab" ? "\u0019" : text;
  return { code, text: sent, plain: sent, with: held };
}

export const usage = pids => JSON.parse(execFileSync(process.env.TRIAL_USAGE, pids.map(String), { encoding: "utf8" }));

export async function family(trial) {
  const { servers } = await trial.state();
  const list = [...await trial.native("processes"), ...servers.map(pid => ({ name: "server", pid }))];
  const all = execFileSync("/bin/ps", ["-axo", "pid=,ppid="], { encoding: "utf8" }).trim().split("\n").map(row => row.trim().split(/\s+/).map(Number));
  for (const [pid, parent] of all) if (servers.includes(parent)) list.push({ name: "worker", pid });
  return [...new Map(list.map(one => [one.pid, one])).values()];
}

export async function spent(trial, ms) {
  const list = await family(trial);
  const before = usage(list.map(({ pid }) => pid));
  await wait(ms);
  const after = usage(list.map(({ pid }) => pid));
  const out = {};
  for (const { name, pid } of list) {
    if (!before[pid] || !after[pid]) continue;
    const kind = name.replace(/ \d+$/, "");
    const held = out[kind] ??= { count: 0, mb: 0, cpu: 0, idle: 0, wake: 0, mw: 0 };
    held.count++;
    held.mb += after[pid].mb;
    held.cpu += (after[pid].cpu - before[pid].cpu) / ms * 100;
    held.idle += (after[pid].idle - before[pid].idle) / ms * 1000;
    held.wake += (after[pid].wake - before[pid].wake) / ms * 1000;
    held.mw += (after[pid].mj - before[pid].mj) / ms * 1000;
  }
  const total = { count: 0, mb: 0, cpu: 0, idle: 0, wake: 0, mw: 0 };
  for (const one of Object.values(out)) for (const key in total) total[key] += one[key];
  const short = one => Object.fromEntries(Object.entries(one).map(([key, value]) => [key, Math.round(value * 10) / 10]));
  return { total: short(total), ...Object.fromEntries(Object.entries(out).map(([key, one]) => [key, short(one)])) };
}

export const spread = list => {
  const kept = list.filter(value => value !== null && Number.isFinite(value)).sort((a, b) => a - b);
  const at = share => kept[Math.min(kept.length - 1, Math.floor(share * kept.length))];
  const short = value => value === undefined ? null : Math.round(value * 10) / 10;
  return { n: kept.length, lost: list.length - kept.length, low: short(kept[0]), mid: short(at(0.5)), p95: short(at(0.95)), high: short(kept.at(-1)) };
};
