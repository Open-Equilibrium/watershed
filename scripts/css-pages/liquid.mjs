import { execFile, spawn } from "node:child_process";
import { join } from "node:path";
import { createInterface } from "node:readline";

const ROOT = join(import.meta.dirname, "../..");
export const LAB = process.env.APP_LAB_FOLDER ?? join(process.env.CARGO_TARGET_DIR ?? join(ROOT, "target"), "app-lab");
const [FRESH, LIMIT] = [100, 40_000];

const WORKER = process.env.APP_WORKER ?? join(LAB, "Liquid.app/Contents/MacOS/liquid-app-worker");

const BROKEN = /^the App worker (is unavailable|is missing|did not start)|\(os error \d+\)$/;

export const checked = folder => new Promise((done, failed) => {
  const env = { ...process.env, APP_WORKER: WORKER };
  execFile(join(LAB, "app_lab"), ["check", folder], { env, timeout: LIMIT, maxBuffer: 1 << 26 }, (error, shown, said) => {
    if (error === null) return done(null);
    const message = `${shown}\n${said}`.match(/^error: (.*)$/m)?.[1];
    if (error.code === 1 && message && !BROKEN.test(message)) return done(message);
    failed(new Error(`the check broke: ${message ?? error.code ?? error.signal}`));
  });
});

export class Liquid {
  #child = null;
  #lines = null;
  #jobs = 0;
  #fault = null;

  #start() {
    const program = join(LAB, "Liquid.app/Contents/MacOS/Liquid");
    const env = { ...process.env, APP_LAB: join(LAB, "app_lab"), APP_WORKER: WORKER };
    this.#child = spawn(program, ["pages"], { env, stdio: ["pipe", "pipe", "ignore"] });
    this.#lines = createInterface({ input: this.#child.stdout })[Symbol.asyncIterator]();
    this.#jobs = 0;
    this.#fault = null;
    const broke = error => { this.#fault ??= error.message; };
    this.#child.on("error", broke);
    this.#child.stdin.on("error", broke);
  }

  stop() {
    this.#child?.kill("SIGKILL");
    this.#child = null;
  }

  async judge(job) {
    if (this.#jobs++ >= FRESH) this.stop();
    if (!this.#child) this.#start();
    this.#child.stdin.write(`${JSON.stringify(job)}\n`);
    let timer;
    const late = new Promise(done => { timer = setTimeout(done, LIMIT, "late"); });
    try {
      for (;;) {
        const line = await Promise.race([this.#lines.next(), late]);
        if (line === "late" || line.done) {
          this.stop();
          return { failed: line === "late" ? "Liquid did not answer" : `Liquid ended${this.#fault ? `: ${this.#fault}` : ""}` };
        }
        if (!line.value.startsWith("{")) continue;
        const answer = JSON.parse(line.value);
        if (answer.failed) this.stop();
        return answer;
      }
    } finally {
      clearTimeout(timer);
    }
  }
}
