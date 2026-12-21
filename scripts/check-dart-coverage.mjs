import { createReadStream } from "node:fs";
import { createInterface } from "node:readline";

const MINIMUM = 85;
const excluded = /^lib\/src\/(rust\/|session\/backend\.dart$)|\.g\.dart$/;
const lcov = process.argv[2] ?? new URL("../liquid/app/coverage/lcov.info", import.meta.url);
const lines = createInterface({ input: createReadStream(lcov), crlfDelay: Infinity });

function requireValid(valid, reason = "malformed Dart coverage record") {
  if (!valid) throw new Error(reason + " in " + lcov);
}

let record;
let found = 0;
let hit = 0;
for await (const line of lines) {
  if (line.startsWith("SF:")) {
    requireValid(!record && line.length > 3);
    record = { path: line.slice(3) };
  } else if (/^L[FH]:/.test(line)) {
    const field = line.slice(0, 2);
    const value = Number(line.slice(3));
    requireValid(record && !(field in record) && /^L[FH]:\d+$/.test(line) && Number.isSafeInteger(value));
    record[field] = value;
  } else if (line === "end_of_record") {
    requireValid(record && record.LH <= record.LF);
    if (!excluded.test(record.path)) {
      found += record.LF;
      hit += record.LH;
    }
    record = undefined;
  }
}
requireValid(!record && Number.isSafeInteger(found));
requireValid(found, "no Dart lines were measured");
const percent = Number(BigInt(hit) * 10000n / BigInt(found)) / 100;
console.log("Dart line coverage " + percent.toFixed(2) + "% (minimum " + MINIMUM + "%)");
if (percent < MINIMUM) process.exitCode = 1;
