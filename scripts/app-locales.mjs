import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { chromium } from "playwright";
import { compare, SAMPLES } from "./app-locales/compare.mjs";
import { ordered } from "./app-locales/order.mjs";
import { compareOrder } from "./app-locales/order-check.mjs";
import { collect, LANGUAGES } from "./app-locales/table.mjs";

const SDK = join(import.meta.dirname, "../liquid/liquid-app-runtime/src");
const [TABLE, PATTERNS, CODE, ORDER, COLLATE, RECORDED] = ["sdk/locales.js", "sdk/patterns.js", "sdk/intl.js", "sdk/order.js", "sdk/collate.js", "tests/locales.json"].map(name => join(SDK, name));
const { GUESSES, NO_TEXT } = new Function(`${readFileSync(PATTERNS, "utf8")}; return { GUESSES, NO_TEXT };`)();
const SLACK = 1e-4;
const check = process.argv.includes("--check");

function mostly(lists) {
  const counted = new Map();
  for (const [code, symbol] of lists.flat()) counted.set(code, (counted.get(code) ?? new Map()).set(symbol, (counted.get(code)?.get(symbol) ?? 0) + 1));
  return new Map([...counted].map(([code, symbols]) => [code, [...symbols].sort((one, other) => other[1] - one[1])[0][0]]).filter(([code, symbol]) => code !== symbol));
}

function packed(own, usual) {
  const lists = Object.entries(GUESSES).map(([name, guess]) => [name, own[name].map((text, place) => (guess(place, own[name].slice(0, place), own) === text ? "" : text || NO_TEXT)).join("|")]);
  const symbols = new Map(own.symbols.split("|").map(one => [one.slice(0, 3), one.slice(3)]));
  const narrow = own.narrow.filter(([code, symbol]) => symbol !== (usual.get(code) ?? symbols.get(code) ?? code)).map(pair => pair.join("")).join("|");
  return { ...own, ...Object.fromEntries(lists), narrow };
}

function written({ languages: whole, digits }) {
  const usual = mostly(Object.values(whole).map(({ narrow }) => narrow));
  const languages = Object.fromEntries(Object.entries(whole).map(([tag, own]) => [tag, packed(own, usual)]));
  const common = languages["en-US"];
  for (const [tag, own] of Object.entries(languages)) if (own !== common) languages[tag] = Object.fromEntries(Object.entries(own).filter(([name, text]) => text !== common[name]));
  const shared = new Map();
  const texts = Object.values(languages).flatMap(one => Object.values(one));
  for (const text of texts) if (text.length > 40 && texts.filter(other => other === text).length > 1 && !shared.has(text)) shared.set(text, `L${shared.size}`);
  const line = ([name, text]) => `${name}: ${shared.get(text) ?? JSON.stringify(text)}`;
  const rows = Object.entries(languages).map(([tag, own]) => `  ${JSON.stringify(tag)}: {\n${Object.entries(own).map(one => `    ${line(one)},\n`).join("")}  },\n`);
  return `${[...shared].map(([text, name]) => `const ${name} = ${JSON.stringify(text)};\n`).join("")}const CURRENCY_DIGITS = ${JSON.stringify(digits)};\nconst NARROW = ${JSON.stringify([...usual].map(pair => pair.join("")).join("|"))};\nconst LANGUAGES = {\n${rows.join("")}};\n`;
}

const browser = await chromium.launch();
const fresh = async (work, given) => {
  const context = await browser.newContext({ timezoneId: "Europe/Vienna" });
  const found = await (await context.newPage()).evaluate(work, given);
  await context.close();
  return found;
};
const table = written(await fresh(collect, LANGUAGES));
const order = `const ORDER = ${JSON.stringify(await fresh(ordered), null, 1).replace(/[\p{Cf}\p{Co}]/gu, char => [...Array(char.length).keys()].map(at => `\\u${char.charCodeAt(at).toString(16).padStart(4, "0")}`).join(""))};
`;
const code = [table, readFileSync(PATTERNS, "utf8"), readFileSync(CODE, "utf8"), order, readFileSync(COLLATE, "utf8")].join("");
const sorted = await fresh(compareOrder, { code, tags: Object.keys(LANGUAGES) });
const { count, wrong, samples } = await fresh(compare, { code, tags: Object.keys(LANGUAGES), samples: SAMPLES });
await browser.close();
const recorded = `${JSON.stringify(samples, null, 1)}\n`;
for (const line of wrong.filter((_, index) => index % Math.ceil(wrong.length / 40) === 0)) console.error(line);
console.log(`${count} compared, ${wrong.length} differ, table ${Math.round(Buffer.byteLength(table) / 1024)} KB`);
for (const line of sorted.wrong) console.error(line.join(" "));
const astray = sorted.wrong.length > SLACK * sorted.count;
console.log(`${sorted.count} orders compared, ${sorted.wrong.length} differ, table ${Math.round(Buffer.byteLength(order) / 1024)} KB`);
if (process.argv.includes("--sizes")) console.log(table.split("\n").filter(line => line.startsWith("    ")).reduce((all, line) => ({ ...all, [line.trim().split(":")[0]]: (all[line.trim().split(":")[0]] ?? 0) + line.length }), {}));
const kept = path => readFileSync(path, "utf8");
if (check) process.exitCode = wrong.length > 0 || astray || kept(TABLE) !== table || kept(ORDER) !== order || kept(RECORDED) !== recorded ? 1 : 0;
else {
  writeFileSync(TABLE, table);
  writeFileSync(ORDER, order);
  writeFileSync(RECORDED, recorded);
  process.exitCode = wrong.length > 0 || astray ? 1 : 0;
}
