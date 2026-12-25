import { chromium } from "playwright";
import { readFileSync } from "node:fs";
const [root, out, most, ...items] = process.argv.slice(2);
const browser = await chromium.launch();
const page = await browser.newPage({ viewport: { width: 2000, height: 1000 } });
const image = path => `data:image/png;base64,${readFileSync(path).toString("base64")}`;
await page.setContent(`<body style="margin:6px;font:13px sans-serif;background:#888"><div style="display:flex;flex-wrap:wrap;gap:10px">${items.map(item => {
  const [name, shot = "390-light", top = "0"] = item.split(":");
  return `<div style="background:#fff;padding:4px"><b>${name} ${shot}: Chrome | WebKit</b><div style="display:flex;gap:6px">${["chromium", "zoom"].map(one => `<div style="height:${most}px;overflow:hidden;border:1px solid #f0f"><img src="${image(`${root}/${one}/${name}/${shot}.0.png`)}" style="width:${shot.split("-")[0] * (shot.startsWith("7") ? 0.6 : 0.8)}px;display:block;margin-top:-${top}px"></div>`).join("")}</div></div>`;
}).join("")}</div>`);
await page.screenshot({ path: out, fullPage: true });
await browser.close();
