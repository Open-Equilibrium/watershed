import { existsSync, readFileSync } from "node:fs";
import { basename, dirname, join } from "node:path";

const NEAR = 0.1;
const FLAT = "laid out as on a 1x screen";
const DRAWN = ["svg", "canvas", "img", "select", "input", "textarea", "progress", "meter"];
const EFFECTS = {
  backdropFilter: "none", filter: "none", maskImage: "none", mixBlendMode: "normal", clipPath: "none", transform: "none",
  textShadow: "none", boxShadow: "none", backgroundImage: "none", opacity: "1", borderTopLeftRadius: "0px",
};
const LAYOUT = {
  writingMode: "horizontal-tb", columnCount: "auto", zoom: "1", float: "none", position: "static", aspectRatio: "auto",
  letterSpacing: "normal", textTransform: "none", fontVariant: "normal", hyphens: "manual", verticalAlign: "baseline",
};

const kind = look => look.type ? `${look.tag} ${look.type}` : look.tag;
const marks = (look, plain) => Object.keys(plain).filter(name => look[name] !== undefined && look[name] !== plain[name]);
const apart = (a, b) => Math.abs(a - b) > NEAR;

function read(reference) {
  const parents = [];
  const lines = readFileSync(`${reference}.txt`, "utf8").split("\n").slice(1, -1);
  return JSON.parse(readFileSync(`${reference}.json`, "utf8")).map((look, at) => {
    parents[look.depth] = at;
    const numbers = lines[at].trim().split(" | ")[0].split(" ").slice(1).map(Number);
    return { ...look, parent: look.depth > 0 ? parents[look.depth - 1] : -1, want: numbers.length === 4 ? numbers : null };
  });
}

const numbersOf = line => {
  const [box, text = ""] = line.trim().split(" | ");
  return { box: box.split(" ").slice(1).map(Number), lines: text.split(", ").map(part => part.split(" ").map(Number)) };
};
const flatly = path => existsSync(path) ? readFileSync(path, "utf8").split("\n").slice(1, -1).map(numbersOf) : [];
const alike = (a, b, from = 0) => a?.length === b?.length && a.every((value, at) => at < from || !apart(value, b[at]));
const allAlike = (a, b, from) => a.length === b.length && a.every((line, at) => alike(line, b[at], from));

export function flatOf(gaps, path) {
  const flat = flatly(path);
  const matches = gap => "lines" in gap ? allAlike(flat[gap.at]?.lines ?? [], gap.drew) : gap.got && alike(flat[gap.at]?.box, gap.got);
  return [...gaps.keys()].filter(index => matches(gaps[index]));
}

function place(elements, gaps) {
  for (const element of elements) Object.assign(element, { got: element.want, off: false, inner: false });
  for (const gap of gaps) {
    const element = elements[gap.at];
    if (!element) continue;
    element.off = true;
    if ("lines" in gap) element.lines = gap;
    else element.got = gap.got;
  }
}

function layoutCauses(elements, flat) {
  const causes = [];
  const blame = (at, name) => {
    causes.push({ at, name });
    for (let up = at; up >= 0; up = elements[up].parent) elements[up].inner = true;
  };
  const about = look => `${kind(look)} ${look.display}${marks(look, LAYOUT).map(name => ` ${name}`).join("")}`;
  for (let at = elements.length - 1; at >= 0; at--) {
    const element = elements[at], { want, got, lines } = element;
    if (!element.off) continue;
    if (!want || !got) blame(at, `shown on one side only: ${about(element)}`);
    else if (lines && lines.lines.some((line, index) => lines.drew[index] && lines.lines.length === lines.drew.length && apart(line[2], lines.drew[index][2]))) {
      blame(at, `text width: ${element.font}${element.letterSpacing === "normal" ? "" : " letterSpacing"}`);
    } else if (lines && lines.lines.length !== lines.drew.length && !element.inner) blame(at, `line breaks: ${element.font}`);
    else if (lines && lines.lines.some((line, index) => apart(line[3], lines.drew[index]?.[3] ?? line[3]))) blame(at, allAlike(flat[at]?.lines ?? [], lines.drew, 2) ? FLAT : `text height: ${element.font}`);
    else if (!element.inner && (apart(want[2], got[2]) || apart(want[3], got[3]))) {
      const own = want[3] !== got[3] && apart(want[3], got[3]) ? "height" : "width";
      const held = elements.findIndex(({ parent, off }) => parent === at && off) >= 0;
      blame(at, alike(flat[at]?.box, got, 2) ? FLAT : `${own}${held ? " with content" : ""}: ${about(element)}${element.text > 0 ? " text" : ""}`);
    }
  }
  for (const [at, { want, got, off, inner, lines, parent, font }] of elements.entries()) {
    if (!off || inner || !want || !got) continue;
    const above = elements[parent];
    if (above?.off && above.want && above.got && !apart(want[0] - above.want[0], got[0] - above.got[0]) && !apart(want[1] - above.want[1], got[1] - above.got[1])) {
      if (!lines) continue;
      if (!lines.lines.some((line, index) => apart(line[1] - want[1], lines.drew[index][1] - got[1]) || apart(line[0] - want[0], lines.drew[index][0] - got[0]))) continue;
    }
    if (above?.inner || elements.some(other => other.parent === parent && other.inner)) continue;
    const moved = apart(want[0], got[0]) || apart(want[1], got[1]);
    causes.push({ at, name: moved ? `place: ${about(elements[at])} in ${above?.display ?? "the page"}` : `text place in its box: ${font}` });
  }
  return causes.length > 0 || !elements.some(({ off }) => off) ? causes : [{ at: elements.findIndex(({ off }) => off), name: "place: not traced" }];
}

const over = ([ax, ay, aw, ah], [bx, by, bw, bh]) => Math.max(0, Math.min(ax + aw, bx + bw) - Math.max(ax, bx)) * Math.max(0, Math.min(ay + ah, by + bh) - Math.max(ay, by));

function paintCauses(spots, elements) {
  const moved = elements.filter(({ off }) => off).flatMap(({ want, got, lines }) => lines && want && got && !apart(want[1], got[1]) ? [...lines.lines, ...lines.drew] : [want, got]).filter(Boolean);
  const small = moved.filter(box => box[3] < 200);
  return spots.flatMap(({ kind: off, where, by }) => {
    const wide = [where[0] - 4, where[1] - 4, where[2] + 8, where[3] + 8];
    let best = 0, least = Infinity;
    for (const [at, { want }] of elements.entries()) {
      if (want && over(want, where) >= Math.max(1, where[2] * where[3]) * 0.4 && want[2] * want[3] <= least) [best, least] = [at, want[2] * want[3]];
    }
    const look = elements[best];
    if (look.off || small.some(box => over(box, wide) > 0)) return [];
    const effects = marks(look, EFFECTS);
    const text = `text in ${look.font}`;
    if (DRAWN.includes(look.tag)) return [{ at: best, name: `${off}: ${kind(look)}` }];
    if (off === "place") return [{ at: best, name: `text painted ${Math.round(by * 2) / 2} px off: ${look.font}` }];
    if (["ink", "tone"].includes(off) && look.text > 0) return [{ at: best, name: `${off}: ${text}` }];
    if (look.text > 0 && effects.length === 0) return [{ at: best, name: `${off}: ${text}` }];
    return [{ at: best, name: `${off}: ${effects.join(" ") || `${look.display}${look.borderTopStyle === "none" ? "" : " border"}`}` }];
  });
}

export function causesOf(result, reference) {
  if (result.refused) return [{ at: -1, name: `refused while drawing: ${result.refused.split("\n")[0]}` }];
  if (result.failed) return [{ at: -1, name: `failed: ${result.failed}` }];
  const elements = read(reference), said = (result.said ?? []).map(line => ({ at: -1, name: `said while drawing: ${line.split("\n")[0]}` }));
  place(elements, result.boxes);
  const paint = paintCauses(result.spots, elements);
  const flat = flatly(join(dirname(reference), "flat", `${basename(reference)}.txt`)), asFlat = new Set(result.flat);
  place(elements, result.boxes.filter((_, index) => !asFlat.has(index)));
  return [...asFlat.size > 0 ? [{ at: result.boxes[result.flat[0]].at, name: FLAT }] : [], ...layoutCauses(elements, flat), ...paint, ...said];
}
