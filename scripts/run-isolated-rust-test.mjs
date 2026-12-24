import { spawn, spawnSync } from "node:child_process";
import { once } from "node:events";
import { mkdirSync, mkdtempDisposableSync } from "node:fs";
import { constants, tmpdir } from "node:os";
import { join } from "node:path";

const STOP_LIMIT = 5000;

function endLeftBehind(home) {
  const mark = `WATERSHED_TEST_USER_HOME=${home}`;
  for (let look = 0; look < 20; look++) {
    const all = spawnSync("ps", ["axeww", "-o", "pid=,command="], { encoding: "utf8", maxBuffer: 2 ** 28 });
    const left = (all.stdout ?? "").split("\n").filter((line) => line.includes(mark));
    if (left.length === 0) return;
    for (const line of left) {
      try {
        process.kill(Number.parseInt(line, 10), "SIGKILL");
      } catch (error) {
        if (error.code !== "ESRCH") throw error;
      }
    }
  }
}

const [executable, ...args] = process.argv.slice(2);
if (!executable) {
  console.error("usage: node scripts/run-isolated-rust-test.mjs <executable> [args...]");
  process.exitCode = 2;
} else {
  using root = mkdtempDisposableSync(join(tmpdir(), "watershed-rust-test-"));
  const home = join(root.path, "user-home");
  if (process.platform !== "win32") mkdirSync(home, { mode: 0o700 });
  const child = spawn(executable, args, {
    env: { ...process.env, WATERSHED_TEST_USER_HOME: home }, stdio: "inherit",
  });
  let stopped = false;
  for (const signal of ["SIGINT", "SIGTERM"]) process.on(signal, () => {
    stopped = true;
    child.kill(signal);
    if (signal === "SIGTERM") setTimeout(() => child.kill("SIGKILL"), STOP_LIMIT).unref();
  });
  const [code, signal] = await once(child, "close");
  if (stopped && process.platform !== "win32") endLeftBehind(home);
  if (signal) console.error(executable + ": terminated by " + signal);
  process.exitCode = signal ? 128 + (constants.signals[signal] ?? 0) : code ?? 1;
}
