import { existsSync, writeFileSync } from "node:fs";
import { join, relative } from "node:path";
import { SHOTS, STRIP } from "./chromium.mjs";

const plain = text => String(text).replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/"/g, "&quot;");
const share = (part, all) => `${part} of ${all} (${all ? Math.round(part / all * 1000) / 10 : 0}%)`;

export function ranked(results) {
  const causes = new Map();
  const add = (name, page, found) => {
    if (!causes.has(name)) causes.set(name, new Map());
    const pages = causes.get(name);
    pages.set(page, [...(pages.get(page) ?? []), found]);
  };
  for (const { page, reasons = [], shots = {} } of results) {
    for (const reason of reasons) add(`refused: ${reason}`, page, {});
    for (const [shot, { causes: found }] of Object.entries(shots)) for (const { name, at } of found) add(name, page, { shot, at });
  }
  return [...causes].map(([name, pages]) => ({ name, pages })).sort((a, b) => b.pages.size - a.pages.size);
}

export function summary(results) {
  const judged = results.filter(result => result.state !== "page fault");
  const count = (state, of = judged) => of.filter(result => result.state === state).length;
  const lines = [
    `pages judged: ${judged.length}`,
    `deviating: ${share(judged.length - count("same"), judged.length)}`,
    `  refused: ${count("refused")}, failed: ${count("failed")}, boxes or lines: ${count("boxes")}, pixels only: ${count("pixels")}`,
  ];
  const drawn = judged.filter(result => result.shots);
  const shots = drawn.flatMap(result => Object.values(result.shots));
  lines.push(`drawn, the refused ones without what was refused: ${drawn.length} pages, ${shots.length} views`,
    `  views refused: ${count("refused", shots)}, failed: ${count("failed", shots)}, boxes or lines: ${count("boxes", shots)}, pixels only: ${count("pixels", shots)}, same: ${count("same", shots)}`,
    `  boxes or lines off only as on a 1x screen: ${shots.filter(({ boxes = [], flat = [] }) => boxes.length > 0 && boxes.length === flat.length).length}`,
    `  pixel deviations Chromium's own variation explains: ${shots.reduce((sum, shot) => sum + (shot.own ?? 0), 0)}`);
  const faulty = results.length - judged.length;
  if (faulty > 0) lines.push(`pages Chromium cannot show either: ${faulty}`);
  return lines.join("\n");
}

const STYLE = `body { font: 14px/1.5 system-ui; margin: 24px; } pre { background: #f3f3f3; padding: 12px; }
.shot { display: flex; gap: 8px; margin: 8px 0 24px; } .shot > div { position: relative; width: 32%; } .shot img { width: 100%; display: block; }
.shot .off { background: #fff; } .off img + img { position: absolute; inset: 0; mix-blend-mode: difference; } .off { filter: brightness(4); isolation: isolate; }
i { position: absolute; outline: 2px solid #e00; } summary { cursor: pointer; }`;

function pictures(out, page, shot, result) {
  const [width] = shot.split("-").map(Number);
  const rows = [];
  for (let strip = 0; ; strip++) {
    const [want, got] = ["chromium", "liquid"].map(from => join(out, from, page, `${shot}.${strip}.png`));
    if (!existsSync(want) || !existsSync(got)) break;
    const [a, b] = [want, got].map(path => `<img loading="lazy" src="${plain(encodeURI(relative(out, path)))}">`);
    const rings = [...result.boxes.map(gap => gap.got ?? gap.drew?.[0]), ...result.spots.map(spot => spot.where)].filter(Boolean)
      .filter(([, top]) => top >= strip * STRIP && top < (strip + 1) * STRIP).slice(0, 60)
      .map(([x, y, w, h]) => `<i style="left:${x / width * 100}%;top:calc(${y - strip * STRIP} / ${width} * 100cqw);width:${w / width * 100}%;height:calc(${h} / ${width} * 100cqw)"></i>`).join("");
    rows.push(`<div class="shot"><div>${a}</div><div style="container-type:inline-size">${b}${rings}</div><div class="off">${a}${b}</div></div>`);
  }
  return rows.join("");
}

export function report(out, results, took) {
  const causes = ranked(results);
  const table = causes.slice(0, 200).map(({ name, pages }) => `<tr><td>${pages.size}</td><td>${plain(name)}</td><td>${[...pages.keys()].slice(0, 12).map(page => `<a href="#${page}">${page}</a>`).join(" ")}</td></tr>`).join("\n");
  const parts = results.filter(result => result.state !== "same").map(({ page, state, fault, stuck, reasons = [], shots = {} }) => `<details id="${page}"><summary><b>${page}</b> ${state}</summary><p>${plain(fault ?? "")}${plain(stuck ?? "")}${reasons.map(plain).join("<br>")}</p>${SHOTS.filter(shot => shots[shot] && shots[shot].state !== "same").map(shot => {
    const result = shots[shot];
    const names = [...new Set(result.causes.map(cause => cause.name))].slice(0, 12).map(plain).join("<br>");
    return `<h4>${shot}: ${result.state}</h4><p>${names}</p>${result.boxes ? pictures(out, reasons.length > 0 ? `${page}-peeled` : page, shot, result) : ""}`;
  }).join("")}</details>`).join("\n");
  writeFileSync(join(out, "report.html"), `<!doctype html><meta charset="utf-8"><title>Pages in Chromium and Liquid</title><style>${STYLE}</style>
<h1>Pages in Chromium and Liquid</h1><pre>${plain(summary(results))}\n${plain(took)}</pre><p>Each picture row shows Chromium, Liquid with the deviations marked, and the difference, brightened.</p>
<table><tr><th>Pages</th><th>Cause</th><th>Where</th></tr>${table}</table>${parts}`);
  writeFileSync(join(out, "causes.json"), JSON.stringify(causes.map(({ name, pages }) => ({ name, pages: Object.fromEntries(pages) })), null, 1));
}
