import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

const INLINE = new Set(["a", "abbr", "bdi", "bdo", "big", "cite", "data", "del", "dfn", "ins", "kbd", "q", "rp", "rt", "ruby", "s", "samp", "small", "sub", "sup", "time", "tt", "u", "var"]);
const DRAWN = new Set(["marker", "pattern", "filter", "mask", "clipPath", "symbol", "textPath", "tspan", "foreignObject", "use", "image", "animate", "animateTransform", "title", "desc", "style", "switch", "view"]);
const UNWRAPPED = /^@(layer|supports|scope)\b/;

function skipped(text, at) {
  const open = text[at];
  if (open === '"' || open === "'" || open === "`") {
    for (let end = at + 1; end < text.length; end++) {
      if (text[end] === "\\") end++;
      else if (text[end] === open) return end;
    }
  }
  if (open === "/" && text[at + 1] === "*") return Math.max(at, text.indexOf("*/", at) + 1);
  return at;
}

function closed(text, at, pairs) {
  let depth = 0;
  for (let end = at; end < text.length; end++) {
    const after = skipped(text, end);
    if (after !== end) end = after;
    else if (pairs[text[end]]) depth++;
    else if (Object.values(pairs).includes(text[end]) && --depth === 0) return end;
  }
  return text.length - 1;
}

function next(text, at, stops) {
  for (let end = at; end < text.length; end++) {
    const after = skipped(text, end);
    if (after !== end) end = after;
    else if (text[end] === "(") end = closed(text, end, { "(": ")" });
    else if (stops.includes(text[end])) return end;
  }
  return text.length;
}

function withoutCss(text, at, message) {
  const whole = message.match(/^the property ([\w-]+) is not supported/)?.[1];
  if (whole && !whole.startsWith("--")) {
    const found = new RegExp(`(^|[{;}\\s])${whole}\\s*:`, "g");
    let made = text;
    for (let match; (match = found.exec(made));) {
      const from = match.index + match[1].length;
      const end = next(made, from, ";}");
      made = made.slice(0, from) + made.slice(made[end] === ";" ? end + 1 : end);
      found.lastIndex = match.index;
    }
    if (made !== text) return made;
  }
  let from = at;
  while (from > 0 && !"{};".includes(text[from - 1])) from--;
  const end = next(text, at, "{;}");
  if (text[end] !== "{") return text.slice(0, from) + text.slice(text[end] === ";" ? end + 1 : end);
  const last = closed(text, end, { "{": "}" });
  const kept = UNWRAPPED.test(text.slice(from, end).trim()) ? text.slice(end + 1, last) : "";
  return text.slice(0, from) + kept + text.slice(last + 1);
}

function tagEnd(text, at) {
  for (let end = at; end < text.length; end++) {
    const after = skipped(text, end);
    if (after !== end) end = after;
    else if (text[end] === "{") end = closed(text, end, { "{": "}" });
    else if (text[end] === ">") return end;
  }
  return text.length - 1;
}

const opened = (text, tag) => [...text.matchAll(new RegExp(`<${tag}(?=[\\s/>])`, "g"))].map(match => match.index).reverse();

function withoutProp(text, tag, name) {
  let made = text;
  for (const at of opened(text, tag)) {
    const end = tagEnd(made, at);
    const found = made.slice(at, end).match(new RegExp(`\\s${name}(?=[\\s=/>]|$)`));
    if (!found) continue;
    const from = at + found.index;
    let to = from + found[0].length;
    if (made[to] === "=") to = (made[to + 1] === "{" ? closed(made, to + 1, { "{": "}" }) : skipped(made, to + 1)) + 1;
    made = made.slice(0, from) + made.slice(to);
  }
  return made;
}

function withoutStyle(text, key) {
  const name = key.startsWith("--") ? key : key.replace(/^-/, "").replace(/-([a-z])/g, (_, letter) => letter.toUpperCase());
  const found = new RegExp(`(["']?)(?:${name}|${name[0].toUpperCase()}${name.slice(1)})\\1\\s*:`, "g");
  let made = text;
  for (const match of [...text.matchAll(found)].reverse()) {
    const end = next(made, match.index + match[0].length, ",}");
    made = made.slice(0, match.index) + made.slice(made[end] === "," ? end + 1 : end);
  }
  return made;
}

function withoutTag(text, tag) {
  if (!DRAWN.has(tag)) {
    const other = INLINE.has(tag) ? "span" : "div";
    return text.replace(new RegExp(`(</?)${tag}(?=[\\s/>])`, "g"), `$1${other}`);
  }
  let made = text;
  for (const at of opened(text, tag)) {
    const end = tagEnd(made, at);
    const last = made[end - 1] === "/" ? end + 1 : made.indexOf(`</${tag}>`, end) + tag.length + 3;
    if (last > at) made = made.slice(0, at) + made.slice(last);
  }
  return made;
}

function withoutMarkup(text, message) {
  const about = message.replace(/^Error: /, "");
  const [, input] = about.match(/^<input type="([\w-]+)"> is not supported/) ?? [];
  if (input) return text.replaceAll(`type="${input}"`, 'type="text"');
  const [, tag, rest = ""] = about.match(/^<(\w+)> ?([\s\S]*)$/) ?? [];
  if (!tag) return text;
  if (rest.startsWith("is not supported")) return withoutTag(text, tag);
  const prop = rest.match(/^has no prop ([\w-]+)/)?.[1];
  if (prop) return withoutProp(text, tag, prop);
  const key = rest.match(/^the property ([\w-]+)/)?.[1] ?? rest.match(/^([\w-]+):/)?.[1];
  if (!key) return text;
  const less = withoutProp(text, tag, key.replace(/-([a-z])/g, (_, letter) => letter.toUpperCase()));
  return less !== text ? less : withoutStyle(text, key);
}

export const reasonOf = message => {
  const about = message.replace(/^[\w./-]+:\d+:\d+: /, "").replace(/^Error: /, "");
  const short = about.match(/^(.*?(?:is not supported|has no prop [\w-]+))/s)?.[1] ?? about.split(/[;\n]/)[0];
  return short.replace(/^the property /, "").replace(/ is not supported$/, "").replace(/\d+(\.\d+)?/g, "0").slice(0, 90);
};

export async function peeled(folder, checked) {
  const reasons = [];
  for (let turn = 0; turn < 400; turn++) {
    const message = await checked(folder);
    if (message === null) return { reasons, clean: true };
    const [, file, line, column, about] = message.match(/^([\w./-]+):(\d+):(\d+): ([\s\S]*)$/) ?? [];
    reasons.push(reasonOf(message));
    if (!file) return { reasons, clean: false };
    const path = join(folder, file), text = readFileSync(path, "utf8");
    const lines = text.split("\n");
    const at = lines.slice(0, Number(line) - 1).reduce((sum, held) => sum + held.length + 1, 0) + Number(column) - 1;
    const less = file.endsWith(".css") ? withoutCss(text, at, about) : withoutMarkup(text, about);
    if (less === text) return { reasons, clean: false, stuck: message };
    writeFileSync(path, less);
  }
  return { reasons, clean: false };
}
