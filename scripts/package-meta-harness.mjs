import { join } from "node:path";
import { runPython } from "./run-python.mjs";

process.exitCode = runPython(["-I", join(import.meta.dirname, "package_meta_harness.py"), ...process.argv.slice(2)]);
