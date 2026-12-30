import { mkdirSync, existsSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { join, posix } from "node:path";
import { chromium } from "playwright";
import { CHROMIUM, measure } from "../css-measure.mjs";

const { babelTransform } = createRequire(import.meta.resolve("playwright/package.json"))("./lib/transform/babelBundle.js");
const HERE = import.meta.dirname;
const ORIGIN = "http://app.test/";
const TYPES = { ttf: "font/ttf", otf: "font/otf", woff: "font/woff", woff2: "font/woff2", png: "image/png", jpg: "image/jpeg", jpeg: "image/jpeg", gif: "image/gif", webp: "image/webp", svg: "image/svg+xml", css: "text/css" };
export const [HEIGHT, STRIP, HELD] = [800, 2000, 10_000];
export const SHOTS = [390, 760].flatMap(width => ["light", "dark"].map(theme => `${width}-${theme}`));

export const ENGINES = {
  reference: {},
  gpu: { args: ["--enable-gpu", "--use-angle=metal", "--enable-gpu-rasterization", "--ignore-gpu-blocklist"] },
  flat: { real: false },
};

const TOKENS = readFileSync(join(HERE, "../../liquid/app/lib/src/theme/tokens.g.dart"), "utf8");
const NAMES = { accent: "accent", text: "text", "text-muted": "textMuted", background: "card", surface: "surface", border: "border", success: "success", warning: "warning", danger: "danger", data1: "data1", data2: "data2", data3: "data3" };
export function themeOf(name) {
  const palette = TOKENS.split(`static const ${name} = WsPalette(`)[1].split(");\n")[0];
  return Object.fromEntries(Object.entries(NAMES).map(([liquid, token]) =>
    [liquid, `#${palette.match(new RegExp(`\\b${token}: Color\\(0xFF(\\w{6})\\)`))[1].toLowerCase()}`]));
}
const variables = name => Object.entries(themeOf(name)).map(([key, value]) => `--liquid-${key}: ${value};`).join(" ");
export const paletteOf = () => JSON.stringify([themeOf("light"), themeOf("dark")]);
const PAGE = `<!doctype html><html><head><meta charset="utf-8"><title>App</title><style>@layer liquid {
:root { color-scheme: light dark; ${variables("light")} }
@media (prefers-color-scheme: dark) { :root { ${variables("dark")} } }
html { font-family: system-ui; line-height: 1.4; color: var(--liquid-text); background: var(--liquid-background); }
body { margin: 0; }
}</style><script type="importmap">{"imports":{"liquid:app":"/liquid-app.js"}}</script></head><body></body></html>`;
const START = `import { show } from "liquid:app"; import declared from "/app.ts"; import View from "/ui.tsx"; show(View, declared);`;

const FILES = /^(import\b[^;"]*"[^"]+\.(?:css|png|jpe?g|gif|webp|svg|ttf|otf|woff2?))";/gm;

export function transformed(name, source) {
  const jsx = { jsx: "react", jsxFactory: "__h", jsxFragmentFactory: "__Fragment" };
  const { code } = babelTransform(source, `/app/${name}`, true, [], true, jsx);
  return `import { h as __h, Fragment as __Fragment } from "liquid:app"; ${code.replace(FILES, '$1?module";')}`;
}

function served(folder, url) {
  const name = decodeURIComponent(url.pathname.slice(1));
  const script = body => ({ contentType: "text/javascript", body });
  if (name === "") return { contentType: "text/html", body: PAGE };
  if (name === "liquid-app.js") return script(readFileSync(join(HERE, "react.js"), "utf8"));
  if (name === "start.js") return script(START);
  if (url.search === "?module") {
    if (!name.endsWith(".css")) return script(`export default ${JSON.stringify(name)};`);
    return script(`const link = Object.assign(document.createElement("link"), { rel: "stylesheet", href: ${JSON.stringify(`/${name}`)} });
document.head.append(link); await new Promise((done, failed) => Object.assign(link, { onload: done, onerror: failed }));`);
  }
  const found = [name, `${name}.ts`, `${name}.tsx`, posix.join(name, "index.ts"), posix.join(name, "index.tsx")]
    .find(path => existsSync(join(folder, path)) && statSync(join(folder, path)).isFile());
  if (!found) return { status: 404, body: "" };
  if (/\.tsx?$/.test(found)) return script(transformed(found, readFileSync(join(folder, found), "utf8")));
  return { contentType: TYPES[found.split(".").pop()] ?? "text/plain", body: readFileSync(join(folder, found)) };
}

function frozen(held) {
  const svg = document.querySelector("svg");
  svg.pauseAnimations();
  svg.setCurrentTime(held / 1000);
  for (const animation of document.getAnimations().filter(({ playState }) => playState !== "paused")) {
    animation.pause();
    animation.currentTime = held;
    animation.commitStyles();
  }
  const moves = [...svg.querySelectorAll("animate, animateTransform, animateMotion")];
  const matrix = ({ a, b, c, d, e, f }) => `matrix(${[a, b, c, d, e, f].join()})`;
  const listed = (list, one) => Array.from(list, one).join(" ");
  const attribute = (moved, name) => {
    const own = moved[name]?.animVal;
    if (name === "points") return listed(moved.animatedPoints, ({ x, y }) => `${x},${y}`);
    if (own instanceof SVGRect) return listed([own.x, own.y, own.width, own.height], String);
    if (own instanceof SVGTransformList) return listed(own, ({ matrix: held }) => matrix(held));
    if (own instanceof SVGLength) return own.valueAsString;
    if (own instanceof SVGLengthList) return listed(own, held => held.valueAsString);
    if (own instanceof SVGNumberList) return listed(own, held => held.value);
    if (["number", "string"].includes(typeof own)) return `${own}`;
    throw new Error(`the movement of ${name} on <${moved.localName}> cannot be held still`);
  };
  const looks = moves.filter(({ targetElement: moved }) => moved).map(({ localName, targetElement: moved, attributes }) => {
    const name = localName === "animateMotion" ? "transform" : attributes.attributeName.value;
    const styled = localName === "animate" ? name in svg.style && name !== "offset" : name === "transform";
    if (!styled) {
      const held = attribute(moved, name);
      return () => moved.setAttribute(name, held);
    }
    if (localName === "animate" || moved === svg) {
      const held = getComputedStyle(moved)[name];
      return () => moved.style.setProperty(name, held);
    }
    const held = matrix(moved.parentElement.getScreenCTM().inverse().multiply(moved.getScreenCTM()));
    return () => Object.assign(moved.style, { transform: held, transformOrigin: "0 0", transformBox: "view-box", translate: "none", rotate: "none", scale: "none" });
  });
  for (const hold of looks) hold();
  for (const element of [svg, ...svg.querySelectorAll("*")]) if (getComputedStyle(element).animationName !== "none") element.style.animation = "none";
  for (const move of moves) move.remove();
  return new XMLSerializer().serializeToString(svg);
}

export async function stilled({ context, theme }, answer) {
  const source = answer.contentType === TYPES.svg ? `${answer.body}` : "";
  if (!/<animate|@keyframes/.test(source)) return answer;
  const page = await context.newPage();
  try {
    await page.emulateMedia({ colorScheme: theme });
    await page.setContent(source);
    return { ...answer, body: await page.evaluate(frozen, HELD) };
  } finally {
    await page.close();
  }
}

function looks() {
  const out = [];
  const pen = new OffscreenCanvas(1, 1).getContext("2d");
  const width = family => {
    pen.font = `40px ${family}`;
    return pen.measureText("The five boxing wizards jump quickly 0123").width;
  };
  const known = new Map();
  const fontOf = families => {
    for (const family of families.split(",").map(name => name.trim())) {
      if (!known.has(family)) {
        known.set(family, /^(serif|sans-serif|monospace|cursive|fantasy|system-ui)$/.test(family) || ["monospace", "serif"].some(other => width(`${family}, ${other}`) !== width(other)));
      }
      if (known.get(family)) return /^(system-ui|BlinkMacSystemFont)$/.test(family) ? "system-ui" : family.replace(/"/g, "");
    }
    return "the default font";
  };
  const visit = (element, depth) => {
    const style = getComputedStyle(element);
    const pick = names => Object.fromEntries(names.map(name => [name, style[name]]));
    out.push({ depth, tag: element.localName, name: [element.localName, ...element.classList].join("."), type: element.localName === "input" ? element.type : "",
      text: [...element.childNodes].filter(node => node.nodeType === 3).reduce((sum, node) => sum + node.data.trim().length, 0), font: fontOf(style.fontFamily),
      ...pick(["display", "position", "float", "fontFamily", "fontSize", "fontWeight", "fontStyle", "lineHeight", "letterSpacing", "color", "whiteSpace", "textAlign", "overflowX", "transform", "filter", "backdropFilter", "backgroundImage", "boxShadow", "textShadow", "maskImage", "clipPath", "mixBlendMode", "gridTemplateColumns", "flexWrap", "width", "height", "aspectRatio", "verticalAlign", "writingMode", "direction", "textTransform", "fontVariant", "fontFeatureSettings", "hyphens", "columnCount", "zoom", "opacity", "borderTopStyle", "borderTopLeftRadius"]) });
    if (!element.matches("svg, select, img")) for (const child of element.querySelectorAll(":scope > :not(br)")) visit(child, depth + 1);
  };
  for (const element of document.body.children) visit(element, 0);
  return out;
}

function colours() {
  const pen = new OffscreenCanvas(1, 1).getContext("2d", { willReadFrequently: true });
  const known = new Map();
  const parts = colour => {
    if (!known.has(colour)) {
      pen.clearRect(0, 0, 1, 1);
      pen.fillStyle = colour;
      pen.fillRect(0, 0, 1, 1);
      known.set(colour, [...pen.getImageData(0, 0, 1, 1).data]);
    }
    return known.get(colour);
  };
  const out = [];
  const visit = element => {
    const style = getComputedStyle(element);
    const written = [...element.childNodes].some(node => node.nodeType === 3 && node.data.trim());
    const text = written && style.webkitTextFillColor === style.color && style.backgroundClip !== "text";
    out.push([text ? parts(style.color) : null, parts(style.backgroundColor), ...["Left", "Top", "Right", "Bottom"].map(side =>
      parseFloat(style[`border${side}Width`]) > 0 ? parts(style[`border${side}Color`]) : null)]);
    if (!element.matches("svg, select, img")) for (const child of element.querySelectorAll(":scope > :not(br)")) visit(child);
  };
  for (const element of document.body.children) visit(element);
  return out;
}

function drawings() {
  const words = [];
  const shapes = [...document.querySelectorAll("svg *")].filter(element => element.matches("path, rect, circle, ellipse, line, polyline, polygon"))
    .map(element => element.getBoundingClientRect()).filter(({ width, height }) => width > 0 && height > 0).map(({ left, top, width, height }) => [left, top, width, height]);
  const reading = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
  while (reading.nextNode()) {
    const node = reading.currentNode, element = node.parentElement, style = getComputedStyle(element);
    const cut = style.textOverflow !== "clip" || style.webkitLineClamp !== "none";
    if (!node.data.trim() || (!element.ownerSVGElement && !cut)) continue;
    const range = document.createRange();
    range.selectNodeContents(node);
    const box = element.getBoundingClientRect();
    for (const { left, top, right, bottom } of range.getClientRects()) {
      const width = Math.min(right, box.right) - Math.max(left, box.left);
      const height = Math.min(bottom, box.bottom) - Math.max(top, box.top);
      if (width > 1 && height > 1) words.push([Math.max(left, box.left), Math.max(top, box.top), width, height]);
    }
  }
  return { words, shapes };
}

export async function browserOf(engine) {
  const { args = [], executablePath, real = true } = ENGINES[engine];
  const browser = await chromium.launch({ executablePath, args: [...CHROMIUM, ...args, ...real ? ["--force-device-scale-factor=2"] : []] });
  return { browser };
}

export async function stageOf({ browser }) {
  const context = await browser.newContext({ deviceScaleFactor: 2 });
  const stage = { folder: "", theme: "light", faults: [], context };
  await context.route("**/*", async route => {
    const url = new URL(route.request().url());
    if (url.origin !== new URL(ORIGIN).origin) return route.abort();
    try {
      return await route.fulfill(await stilled(stage, served(stage.folder, url)));
    } catch (error) {
      stage.faults.push(error.message);
      return route.abort();
    }
  });
  stage.page = await context.newPage();
  stage.page.on("pageerror", error => stage.faults.push(error.message));
  return stage;
}

export async function record(stage, folder, out, { shots = SHOTS, planted = "", pictures = true } = {}) {
  const { page } = stage;
  mkdirSync(out, { recursive: true });
  Object.assign(stage, { folder, faults: [] });
  for (const shot of shots) {
    const [width, theme] = shot.split("-");
    await page.setViewportSize({ width: Number(width), height: HEIGHT });
    stage.theme = theme;
    await page.emulateMedia({ colorScheme: theme });
    await page.goto(ORIGIN);
    await page.addScriptTag({ type: "module", content: START }).catch(error => stage.faults.push(error.message));
    for (let turn = 0; stage.faults.length === 0 && !await page.evaluate(() => document.body.firstElementChild !== null); turn++) {
      if (turn > 100) stage.faults.push("the page stayed empty");
      await page.waitForTimeout(50);
    }
    if (stage.faults.length > 0) return { faults: [...new Set(stage.faults)] };
    await page.evaluate(async () => {
      const next = globalThis.calmFrame ?? requestAnimationFrame;
      const calm = () => new Promise(done => next(() => next(done)));
      do await calm(); while (globalThis.drawing?.size > 0);
      await document.fonts.ready;
      for (const image of document.images) image.loading = "eager";
      await Promise.all([...document.images].map(image => image.decode().catch(() => {})));
      await calm();
    });
    if (planted && !(stage.planted = await page.evaluate(planted))) return { faults: ["nothing to plant"] };
    await page.evaluate(held => {
      for (const animation of document.getAnimations().filter(({ timeline, playState }) => timeline === document.timeline && playState !== "paused")) {
        animation.pause();
        animation.currentTime = held;
      }
    }, HELD);
    const lines = await page.evaluate(measure);
    writeFileSync(join(out, `${shot}.txt`), `# ${width}${theme === "dark" ? " dark" : ""}\n${lines.join("\n")}\n`);
    if (!pictures) continue;
    writeFileSync(join(out, `${shot}.json`), JSON.stringify(await page.evaluate(looks)));
    writeFileSync(join(out, `${shot}.colours.json`), JSON.stringify(await page.evaluate(colours)));
    writeFileSync(join(out, `${shot}.drawings.json`), JSON.stringify(await page.evaluate(drawings)));
    const height = await page.evaluate(() => Math.max(1, Math.min(document.documentElement.scrollHeight, Math.ceil(document.documentElement.getBoundingClientRect().height))));
    for (let top = 0, strip = 0; top < height; top += STRIP, strip++) {
      const clip = { x: 0, y: top, width: Number(width), height: Math.min(STRIP, height - top) };
      await page.screenshot({ path: join(out, `${shot}.${strip}.png`), fullPage: true, clip });
    }
  }
  return stage.faults.length > 0 ? { faults: [...new Set(stage.faults)] } : {};
}
