import { mkdirSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { parseArgs } from "node:util";
import { chromium } from "playwright";
import { casesOf, filesOf, pictureOf } from "./css-cases.mjs";
import { CHROMIUM, measure } from "./css-measure.mjs";

const root = new URL("../", import.meta.url);
const folder = new URL("liquid/app/test/css_conformance/", root);
const ORIGIN = "http://case.test/";
const HEIGHT = 600;
const PAGES = 3;
const OWN_SPREAD = 2;
const TYPES = { ttf: "font/ttf", png: "image/png", svg: "image/svg+xml" };
const SHARED = readFileSync(new URL("base.css", folder), "utf8");
const BASE = `:root { color-scheme: light dark; } body { margin: 0; }
${SHARED}`;

function asset(url) {
  const name = url.pathname.slice(1);
  const own = readdirSync(folder).includes(name);
  return readFileSync(new URL(own ? name : `../../assets/fonts/${name}`, folder));
}

async function mount({ css, view, entry }) {
  const kept = view.replace(/\{"(.*?)"\}/g, (_, text) => JSON.parse(`"${text}"`).replace(/ /g, "\ue000").replace(/\n/g, "\ue001").replace(/\t/g, "\ue002"));
  const xml = kept.replace(/((?:data|aria)-[a-z-]+)=\{(true|false)\}/g, '$1="$2"').replace(/\s[\w-]+=\{false\}/g, "").replace(/=\{true\}/g, '=""').replace(/=\{(.*?)\}/g, '="$1"');
  const source = new DOMParser().parseFromString(xml, "text/xml");
  const problem = source.querySelector("parsererror");
  if (problem) throw new Error(problem.textContent);
  const SVG = "http://www.w3.org/2000/svg";
  const camel = /^(viewBox|preserveAspectRatio|spreadMethod|pathLength|stdDeviation|filterUnits|(clipPath|mask|maskContent)Units|startOffset|tableValues|(gradient|pattern)\w+|marker(Width|Height|Units)|ref[XY]|tabIndex)$/;
  const names = { className: "class", htmlFor: "for", defaultValue: "value", defaultChecked: "checked" };
  const attribute = (name, drawn) => {
    if (names[name] || !drawn) return names[name] ?? name.toLowerCase();
    return camel.test(name) ? name : name.replace(/[A-Z]/g, c => `-${c.toLowerCase()}`);
  };
  const make = (node, inside) => {
    const drawn = inside || node.localName === "svg";
    const space = drawn ? SVG : /^m(ath|frac|n|o)$/.test(node.localName) ? "http://www.w3.org/1998/Math/MathML" : "http://www.w3.org/1999/xhtml";
    const made = document.createElementNS(space, node.localName);
    for (const { name, value } of node.attributes) {
      made.setAttribute(attribute(name, drawn), value);
    }
    if (made.matches("textarea[value]")) made.append(made.getAttribute("value"));
    for (const child of node.childNodes) {
      if (child.nodeType === 1) made.append(make(child, drawn));
      if (child.nodeType !== 3) continue;
      const lines = child.data.split("\n");
      const text = lines.map((line, at) => {
        const start = at > 0 ? line.trimStart() : line;
        return at < lines.length - 1 ? start.trimEnd() : start;
      }).filter(Boolean).join(" ").replace(/\ue000/g, " ").replace(/\ue001/g, "\n").replace(/\ue002/g, "\t");
      if (text) made.append(text);
    }
    if (made.matches("select[value]")) {
      const chosen = made.getAttribute("value").replace(/[[\]']/g, "").split(",");
      for (const option of made.options) option.selected = chosen.includes(option.value);
    }
    return made;
  };
  const style = document.createElement("style");
  style.textContent = css;
  document.head.append(style);
  if (entry) {
    const more = document.createElement("style");
    more.textContent = `@import "./${entry}";`;
    const loaded = new Promise(done => more.addEventListener("load", done));
    document.head.append(more);
    await loaded;
  }
  await Promise.all([...document.fonts].map(face => face.load().catch(() => null)));
  document.body.append(make(source.documentElement, false));
}

async function sample({ png, step }) {
  const image = await createImageBitmap(await (await fetch(`data:image/png;base64,${png}`)).blob());
  const canvas = new OffscreenCanvas(image.width, image.height);
  const context = canvas.getContext("2d");
  context.drawImage(image, 0, 0);
  const { data, width, height } = context.getImageData(0, 0, image.width, image.height);
  const pixel = (x, y) => [...data.slice((y * width + x) * 4, (y * width + x) * 4 + 3)];
  const spread = (x, y, steps) => {
    const near = steps.flatMap(dy => steps.map(dx => pixel(
      Math.min(Math.max(x + dx, 0), width - 1), Math.min(Math.max(y + dy, 0), height - 1))));
    return Math.max(...[0, 1, 2].map(channel => {
      const values = near.map(colour => colour[channel]);
      return Math.max(...values) - Math.min(...values);
    }));
  };
  const read = (x, y) => {
    if (spread(x, y, [-1, 0, 1]) > 24) return null;
    const flat = spread(x, y, [-2, -1, 0, 1, 2]) === 0;
    return pixel(x, y).reduce((packed, value) => packed * 256 + value, flat ? 1 : 0);
  };
  const rows = [];
  for (let y = step / 2; y < height; y += step) {
    const row = [];
    for (let x = step / 2; x < width; x += step) row.push(read(x | 0, y | 0));
    rows.push(row);
  }
  return rows;
}

const colourOf = packed => [16, 8, 0].map(bits => packed >> bits & 255);

function agreed(gpu, software) {
  const point = (held, y, x) => {
    const other = software[y]?.[x];
    if (typeof held !== "number" || typeof other !== "number") return "-";
    const [colour, soft] = [colourOf(held), colourOf(other)];
    if (gpu === software ? held < 1 << 24 : colour.some((value, at) => Math.abs(value - soft[at]) > OWN_SPREAD)) return "-";
    const hex = colour.map(value => value.toString(16).padStart(2, "0")).join("");
    return hex.replace(/^(.)\1(.)\2(.)\3$/, "$1$2$3");
  };
  const rows = [];
  for (const [y, colours] of gpu.entries()) {
    const row = colours.map((colour, x) => point(colour, y, x));
    while (row.at(-1) === "fff") row.pop();
    const runs = [];
    for (const colour of row) {
      if (runs.at(-1)?.[0] === colour) runs.at(-1)[1]++;
      else runs.push([colour, 1]);
    }
    rows.push(runs.map(([colour, count]) => count > 1 ? `${colour}*${count}` : colour).join(" ") || "fff");
  }
  while (rows.at(-1) === "fff") rows.pop();
  const runs = [];
  for (const row of rows) {
    if (runs.at(-1)?.[1] === row) runs.at(-1)[0]++;
    else runs.push([1, row]);
  }
  return runs.map(([count, row]) => `${count}x ${row}`);
}

async function settle(page, { options }) {
  const centre = async selector => {
    const { x, y, width, height } = await page.locator(selector).first().boundingBox();
    await page.mouse.move(x + width / 2, y + height / 2);
  };
  if (options.modal) await page.locator(options.modal).evaluate(element => element.showModal());
  if (options.scroll) {
    const [selector, top, left] = options.scroll.split(",");
    await page.locator(selector).evaluateAll((all, [y, x]) => all.forEach(element => {
      element.scrollTop = y;
      if (x) element.scrollLeft = x;
    }), [top, left].map(Number));
    await page.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))));
  }
  if (options.hover) await centre(options.hover);
  if (options.active) {
    await centre(options.active);
    await page.mouse.down();
  }
  if (options.focus) await page.locator(options.focus).focus();
}

async function snapshots(page, tools, item, scale, engine) {
  const { options } = item;
  const out = [];
  for (const width of (options.widths ?? "400").split(",").map(Number)) {
    for (const theme of options.dark ? ["light", "dark"] : ["light"]) {
      await page.setViewportSize({ width, height: HEIGHT });
      await page.emulateMedia({ colorScheme: theme, reducedMotion: options.reduced ? "reduce" : "no-preference" });
      await page.mouse.move(width - 1, HEIGHT - 1);
      await page.goto(`${ORIGIN}?${cases.indexOf(item)}`);
      await page.evaluate(mount, { css: `${BASE}\n${item.css}\n${item.chrome}`, view: item.view, entry: item.sheets[0]?.[0] });
      await page.evaluate(() => Promise.all([document.fonts.ready, ...[...document.images].map(image => image.decode())]));
      if (item.script) await page.evaluate(script => new Function("canvas", script)(document.querySelector("canvas")), item.script);
      await settle(page, item);
      for (const time of options.at?.split(",").map(Number) ?? [null]) {
        if (time !== null) await page.evaluate(at => {
          globalThis.held ??= document.getAnimations().filter(animation => animation.timeline === document.timeline && animation.playState !== "paused");
          for (const animation of globalThis.held) {
            animation.pause();
            animation.currentTime = at;
          }
        }, time);
        out.push(`# ${width}${scale === 1 ? "" : ` ${scale}x`}${theme === "dark" ? " dark" : ""}${time === null ? "" : ` at=${time}`}`);
        out.push(...await page.evaluate(measure));
        if (!options.paint) continue;
        const height = await page.evaluate(() => Math.max(1, Math.ceil(document.documentElement.getBoundingClientRect().height)));
        const png = (await page.screenshot({ fullPage: true, clip: { x: 0, y: 0, width, height } })).toString("base64");
        if (process.env.CSS_PICTURES) writeFileSync(`${process.env.CSS_PICTURES}/${pictureOf(item, { width, dark: theme === "dark", time, scale, engine })}`, png, "base64");
        out.push(await tools.evaluate(sample, { png, step: Number(options.paint) * scale }));
      }
      if (options.active) await page.mouse.up();
    }
  }
  return out;
}

const { values: { check }, positionals: only } = parseArgs({ allowPositionals: true, options: { check: { type: "boolean", default: false } } });
const files = filesOf(only, readdirSync(new URL("cases/", folder)));
const cases = files.flatMap(file => casesOf(file, readFileSync(new URL(`cases/${file}`, folder), "utf8"), SHARED));
const GPU = ["--enable-gpu", "--ignore-gpu-blocklist", "--enable-gpu-rasterization", "--min-height-for-gpu-raster-tile=2048", "--disable-partial-raster"];

async function drawn(engine, options, scale) {
  const [waiting, found] = [[...cases], new Map()];
  const browser = await chromium.launch({ ...options, args: [...CHROMIUM, ...options.args, `--force-device-scale-factor=${scale}`] });
  await Promise.all(Array.from({ length: PAGES }, async () => {
    const context = await browser.newContext({ deviceScaleFactor: scale });
    await context.route("**/*", route => {
      const url = new URL(route.request().url());
      if (url.pathname === "/nothing.eot") return route.abort();
      if (url.pathname === "/") return route.fulfill({ contentType: "text/html", body: "<!doctype html><title>Case</title>" });
      const sheet = url.pathname.endsWith(".css") && new Map(cases[new URL(route.request().frame().url()).search.slice(1)].sheets).get(url.pathname.slice(1));
      if (sheet) return route.fulfill({ contentType: "text/css", body: sheet });
      return route.fulfill({ contentType: TYPES[url.pathname.split(".").pop()], body: asset(url) });
    });
    const [page, tools] = [await context.newPage(), await context.newPage()];
    while (waiting.length > 0) {
      const item = waiting.shift();
      found.set(item, await snapshots(page, tools, item, scale, engine).catch(error => { throw new Error(`${item.file} ${item.name}: ${error.message}`); }));
    }
  }));
  await browser.close();
  return found;
}

for (const item of cases) item.expected = [];
for (const scale of [1, 2]) {
  const [gpu, software] = await Promise.all([drawn("gpu", { channel: "chromium", args: GPU }, scale), drawn("software", { args: [] }, scale)]);
  for (const item of cases) {
    const [one, other] = [gpu.get(item), software.get(item)];
    const spoken = one.find((line, at) => !Array.isArray(line) && line !== other[at]);
    if (spoken) console.log(`${item.file} ${item.name} ${scale}x: drawn in software, because the browser follows the language of this Mac: ${spoken}`);
    item.expected.push(...other.flatMap((line, at) => Array.isArray(line) ? [":", ...agreed(spoken || item.options.software ? line : one[at], line)] : [line]));
  }
}
mkdirSync(new URL("expected/", folder), { recursive: true });
const stale = files.filter(file => {
  const path = new URL(`expected/${file}`, folder);
  const text = cases.filter(item => item.file === file).map(item => `=== ${item.name} ${item.mark}\n${item.expected.join("\n")}\n`).join("");
  if (!check) writeFileSync(path, text);
  else return readFileSync(path, "utf8") !== text;
  return false;
});
if (stale.length > 0) {
  console.error(`The Chromium reference is out of date for ${stale.join(", ")}; run node scripts/css-reference.mjs`);
  process.exitCode = 1;
} else console.log(`${cases.length} cases ${check ? "match" : "written"}.`);
