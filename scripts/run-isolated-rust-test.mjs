import { spawn } from "node:child_process";
import { once } from "node:events";
import { mkdirSync, mkdtempDisposableSync } from "node:fs";
import { constants, tmpdir } from "node:os";
import { join } from "node:path";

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
  for (const signal of ["SIGINT", "SIGTERM"]) process.on(signal, () => child.kill(signal));
  const [code, signal] = await once(child, "close");
  if (signal) console.error(executable + ": terminated by " + signal);
  process.exitCode = signal ? 128 + (constants.signals[signal] ?? 0) : code ?? 1;
}
