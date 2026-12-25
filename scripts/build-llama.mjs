#!/usr/bin/env node
import { createHash } from "node:crypto";
import { execFileSync } from "node:child_process";
import { copyFileSync, mkdirSync, mkdtempDisposableSync, readFileSync, readdirSync, renameSync, rmSync, writeFileSync } from "node:fs";
import { availableParallelism, tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { downloadLocked, lockLines } from "./locked-download.mjs";

const crate = fileURLToPath(new URL("../liquid/liquid-model-runtime/", import.meta.url));
const lock = join(crate, "../llama.lock");
const engine = join(crate, "engine");
const LIBRARIES = ["src/libllama.a", "ggml/src/libggml.a", "ggml/src/libggml-base.a", "ggml/src/libggml-cpu.a", "ggml/src/ggml-metal/libggml-metal.a"];
const HEADERS = ["include/llama.h", ...["ggml.h", "ggml-alloc.h", "ggml-backend.h", "ggml-cpu.h", "ggml-opt.h", "gguf.h"].map(name => `ggml/include/${name}`)];
const OPTIONS = {
  CMAKE_BUILD_TYPE: "Release",
  CMAKE_OSX_ARCHITECTURES: "arm64",
  CMAKE_OSX_DEPLOYMENT_TARGET: "12.0",
  BUILD_SHARED_LIBS: "OFF",
  GGML_NATIVE: "OFF",
  GGML_CCACHE: "OFF",
  GGML_ACCELERATE: "OFF",
  GGML_BLAS: "OFF",
  GGML_OPENMP: "OFF",
  GGML_RPC: "OFF",
  GGML_METAL: "ON",
  GGML_METAL_EMBED_LIBRARY: "ON",
  LLAMA_OPENSSL: "OFF",
  LLAMA_BUILD_COMMON: "OFF",
  LLAMA_BUILD_TESTS: "OFF",
  LLAMA_BUILD_TOOLS: "OFF",
  LLAMA_BUILD_EXAMPLES: "OFF",
  LLAMA_BUILD_SERVER: "OFF",
  LLAMA_BUILD_APP: "OFF",
};

const digest = path => createHash("sha256").update(readFileSync(path)).digest("hex");
const INPUTS = ["../../llama.lock", "../../../scripts/build-llama.mjs"];
const inventory = files => files.map(file => `${digest(join(engine, file))}  ${file}\n`).join("");
const name = path => path.split("/").at(-1);

function built() {
  try {
    const kept = readFileSync(join(engine, "built.txt"), "utf8");
    const files = kept.trimEnd().split("\n").map(line => line.slice(66));
    return INPUTS.every(input => files.includes(input)) && files.length > INPUTS.length && inventory(files) === kept;
  } catch {
    return false;
  }
}

if (process.platform !== "darwin" || process.arch !== "arm64") {
  throw new Error("llama.cpp is built only on a Mac with Apple silicon");
}
if (built()) process.exit(0);

const [[, commit, expected]] = lockLines(lock);
using temp = mkdtempDisposableSync(join(tmpdir(), "liquid-llama-"));
const archive = join(temp.path, "llama.tar.gz");
const source = join(temp.path, "source");
const build = join(temp.path, "build");
const url = `https://codeload.github.com/ggml-org/llama.cpp/tar.gz/${commit}`;
await downloadLocked({ name: "llama.cpp", url, file: archive, algorithm: "sha-256", encoding: "hex", expected });
mkdirSync(source);
execFileSync("tar", ["-xzf", archive, "-C", source, "--strip-components", "1"]);
const run = args => execFileSync("cmake", args, { stdio: ["ignore", 2, 2] });
run(["-S", source, "-B", build, "-Wno-dev", ...Object.entries(OPTIONS).map(([key, value]) => `-D${key}=${value}`)]);
run(["--build", build, "--target", "llama", "--parallel", String(availableParallelism())]);

const made = `${engine}.${process.pid}`;
rmSync(made, { recursive: true, force: true });
mkdirSync(made);
for (const path of LIBRARIES) copyFileSync(join(build, path), join(made, name(path)));
for (const path of [...HEADERS, "LICENSE"]) copyFileSync(join(source, path), join(made, name(path)));
rmSync(engine, { recursive: true, force: true });
renameSync(made, engine);
writeFileSync(join(engine, "built.txt"), inventory([...INPUTS, ...readdirSync(engine).sort()]));
