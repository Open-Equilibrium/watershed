import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { chromium } from "playwright";
import { compare, SAMPLES } from "./app-locales/compare.mjs";
import { collect, LANGUAGES } from "./app-locales/table.mjs";

const SDK = join(import.meta.dirname, "../liquid/liquid-app-runtime/src");
const [TABLE, CODE, RECORDED] = [join(SDK, "sdk/locales.js"), join(SDK, "sdk/intl.js"), join(SDK, "tests/locales.json")];
const check = process.argv.includes("--check");

function written({ languages, digits }) {
  const shared = new Map();
  const texts = Object.values(languages).flatMap(one => Object.values(one));
  for (const text of texts) if (text.length > 40 && texts.filter(other => other === text).length > 1 && !shared.has(text)) shared.set(text, `L${shared.size}`);
  const line = ([name, text]) => `${name}: ${shared.get(text) ?? JSON.stringify(text)}`;
  const rows = Object.entries(languages).map(([tag, own]) => `  ${JSON.stringify(tag)}: {\n${Object.entries(own).map(one => `    ${line(one)},\n`).join("")}  },\n`);
  return `${[...shared].map(([text, name]) => `const ${name} = ${JSON.stringify(text)};\n`).join("")}const CURRENCY_DIGITS = ${JSON.stringify(digits)};\nconst LANGUAGES = {\n${rows.join("")}};\n`;
}

const browser = await chromium.launch();
const page = await (await browser.newContext({ timezoneId: "Europe/Vienna" })).newPage();
const table = written(await page.evaluate(collect, LANGUAGES));
const { count, wrong, samples } = await page.evaluate(compare, { code: table + readFileSync(CODE, "utf8"), tags: Object.keys(LANGUAGES), samples: SAMPLES });
await browser.close();
const recorded = `${JSON.stringify(samples, null, 1)}\n`;
for (const line of wrong.filter((_, index) => index % Math.ceil(wrong.length / 40) === 0)) console.error(line);
console.log(`${count} compared, ${wrong.length} differ, table ${Math.round(Buffer.byteLength(table) / 1024)} KB`);
const kept = path => readFileSync(path, "utf8");
if (check) process.exitCode = wrong.length > 0 || kept(TABLE) !== table || kept(RECORDED) !== recorded ? 1 : 0;
else {
  writeFileSync(TABLE, table);
  writeFileSync(RECORDED, recorded);
  process.exitCode = wrong.length > 0 ? 1 : 0;
}
