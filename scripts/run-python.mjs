import { spawnSync as spawn } from "node:child_process";

const probe = ["-c", "import sys; raise SystemExit(sys.version_info < (3, 11))"];

export function runPython(args, { platform = process.platform, spawnSync = spawn, stderr = process.stderr } = {}) {
  function fail(code, message) {
    stderr.write(message + "\n");
    return code;
  }
  if (!args.length) return fail(2, "usage: node scripts/run-python.mjs <python-args...>");
  const candidates = platform === "win32" ? ["py -3", "python3", "python"] : ["python3", "python"];
  for (const candidate of candidates) {
    const [cmd, ...flags] = candidate.split(" ");
    for (const step of [probe, args]) {
      const result = spawnSync(cmd, [...flags, ...step], { stdio: step === probe ? "ignore" : "inherit" });
      if (result.error?.code === "ENOENT") break;
      if (result.error) return fail(1, cmd + ": " + result.error.message);
      if (result.signal) return fail(1, cmd + ": stopped by signal " + result.signal);
      if (step === args) return result.status ?? 1;
      if (result.status !== 0) break;
    }
  }
  return fail(127, "missing Python 3.11+ interpreter: tried " + candidates.join(", "));
}

if (import.meta.main) process.exitCode = runPython(process.argv.slice(2));
