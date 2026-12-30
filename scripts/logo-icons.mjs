import { createHash } from "node:crypto";
import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { chromium } from "playwright";

const app = join(import.meta.dirname, "../liquid/app");
const linux = join(app, "linux/package/icons");
const macos = join(app, "macos/Runner/Assets.xcassets/AppIcon.appiconset");
const svg = readFileSync(join(import.meta.dirname, "../docs/design/liquid-logo.svg"));
const logo = `data:image/svg+xml;base64,${svg.toString("base64")}`;
const browser = await chromium.launch();
try {
  const page = await browser.newPage();
  async function draw(size, body, path) {
    await page.setViewportSize({ width: size, height: size });
    await page.setContent(`<style>body { margin: 0; overflow: hidden } img, svg { display: block }</style>${body}`);
    await page.locator("img").evaluate(image => image.decode());
    return page.screenshot({ path, omitBackground: true });
  }
  for (const size of [16, 24, 32, 48, 64, 128, 256, 512]) {
    await draw(size, `<svg width="0" height="0" style="position: absolute"><filter id="edge" x="0" y="0" width="1" height="1" color-interpolation-filters="sRGB">
        <feMorphology in="SourceAlpha" radius="${Math.max(1, size / 128)}" result="inside"/>
        <feFlood flood-color="#fff" flood-opacity=".12"/>
        <feComposite in2="SourceAlpha" operator="in"/>
        <feComposite in2="inside" operator="out"/>
        <feComposite in2="SourceGraphic" operator="over"/>
      </filter></svg><img width="${size}" height="${size}" style="filter: url(#edge)" src="${logo}">`, join(linux, `${size}.png`));
  }
  const grid = await draw(1024, `<img width="824" height="824" style="margin: 100px; filter: drop-shadow(0 10px 10px rgb(0 0 0 / .28))" src="${logo}">`,
    join(macos, "app_icon_1024.png"));
  for (const size of [16, 32, 64, 128, 256, 512]) {
    await draw(size, `<img width="${size}" height="${size}" src="data:image/png;base64,${grid.toString("base64")}">`, join(macos, `app_icon_${size}.png`));
  }
  writeFileSync(join(linux, "logo.sha256"), createHash("sha256").update(svg).digest("hex") + "\n");
} finally {
  await browser.close();
}
