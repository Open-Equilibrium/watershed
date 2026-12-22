import { createHash } from "node:crypto";
import { createWriteStream, readFileSync } from "node:fs";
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
  if (!response.ok) throw new Error(`download ${url}: ${response.status}`);
  const hash = createHash(algorithm);
  const stream = Readable.fromWeb(response.body).on("data", chunk => hash.update(chunk));
  await pipeline(stream, createWriteStream(file));
  if (hash.digest(encoding) !== expected) throw new Error(`${name} failed ${algorithm.toUpperCase()} verification`);
}
