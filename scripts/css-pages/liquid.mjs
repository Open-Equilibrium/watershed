import { execFile, spawn } from "node:child_process";
import { join } from "node:path";
import { createInterface } from "node:readline";

const ROOT = join(import.meta.dirname, "../..");
export const LAB = process.env.APP_LAB_FOLDER ?? join(process.env.CARGO_TARGET_DIR ?? join(ROOT, "target"), "app-lab");
const [FRESH, LIMIT] = [100, 40_000];

const WORKER = process.env.APP_WORKER ?? join(LAB, "Liquid.app/Contents/MacOS/liquid-app-worker");

export const checked = folder => new Promise(done => {
  const env = { ...process.env, APP_WORKER: WORKER };
  execFile(join(LAB, "app_lab"), ["check", folder], { env, timeout: LIMIT, maxBuffer: 1 << 26 }, (error, shown, said) =>
    done(error === null ? null : `${shown}\n${said}`.match(/^error: (.*)$/m)?.[1] ?? `the check ended with ${error.code ?? error.signal}`));
});

export class Liquid {
  #child = null;
  #lines = null;
  #jobs = 0;

  #start() {
    const program = join(LAB, "Liquid.app/Contents/MacOS/Liquid");
    const env = { ...process.env, APP_LAB: join(LAB, "app_lab"), APP_WORKER: WORKER };
    this.#child = spawn(program, ["pages"], { env, stdio: ["pipe", "pipe", "ignore"] });
    this.#lines = createInterface({ input: this.#child.stdout })[Symbol.asyncIterator]();
    this.#jobs = 0;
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
          return { failed: line === "late" ? "Liquid did not answer" : "Liquid ended" };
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
