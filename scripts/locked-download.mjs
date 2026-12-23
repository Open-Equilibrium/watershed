import { createHash, randomUUID } from "node:crypto";
import { createWriteStream, readFileSync, renameSync, rmSync } from "node:fs";
import { Readable } from "node:stream";
import { pipeline } from "node:stream/promises";

export const lockLines = path => readFileSync(path, "utf8").split("\n")
  .filter(line => line.trim() && !line.startsWith("#")).map(line => line.trim().split(/\s+/));

export async function downloadLocked({ name, url, file, algorithm, encoding, expected }) {
  let response;
  try {
    response = await fetch(url);
  } catch (error) {
    throw new Error(`download ${url}: ${error.cause?.message ?? error.message}`);
  }
  if (!response.ok) {
    await response.body?.cancel();
    throw new Error(`download ${url}: ${response.status}`);
  }
  const unverified = `${file}.${randomUUID()}`;
  const hash = createHash(algorithm);
  const stream = Readable.fromWeb(response.body).on("data", chunk => hash.update(chunk));
  try {
    await pipeline(stream, createWriteStream(unverified, { flags: "wx" }));
    if (hash.digest(encoding) !== expected) throw new Error(`${name} failed ${algorithm.toUpperCase()} verification`);
    renameSync(unverified, file);
  } finally {
    rmSync(unverified, { force: true });
  }
}
