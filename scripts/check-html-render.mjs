import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { readdirSync, readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright";
import { assertDecisionPage } from "./check-decision-page.mjs";

const root = new URL("../", import.meta.url);
const decisions = "docs/decisions/open-decisions.html";
const docs = [decisions, ...readdirSync(new URL("docs/concept/", root))
  .filter(name => /^V-Spec_.*\.html$/.test(name)).sort().map(name => "docs/concept/" + name)];
const cli = new URL("cli.js", import.meta.resolve("playwright/package.json"));
const deps = process.platform === "linux" && process.env.CI === "true" ? ["--with-deps"] : [];
execFileSync(process.execPath, [fileURLToPath(cli), "install", ...deps, "chromium"],
  { cwd: root, stdio: "inherit" });

async function check(browser, file, viewport) {
  const page = await browser.newPage({ viewport });
  const errors = [];
  page.on("pageerror", error => errors.push(error.message));
  page.on("console", message => {
    if (message.type() === "error") errors.push(message.text());
  });
  const url = new URL(file, root);
  const label = file + " at " + viewport.width + "px";
  try {
    await page.goto(url.href);
    const layout = await page.evaluate(source => {
      const normalize = text => text.replace(/\s+/g, " ").trim();
      const original = new DOMParser().parseFromString(source, "text/html").querySelector("h1");
      if (!original) throw new Error("Missing h1 in source");
      const host = document.createElement("div");
      host.style.cssText = "position:fixed;left:-10000px";
      host.append(document.importNode(original, true));
      document.body.append(host);
      const expected = normalize(host.firstChild.innerText);
      host.remove();
      const heading = document.querySelector("h1");
      function visible(element) {
        const rect = element.getBoundingClientRect();
        return element.checkVisibility({ checkOpacity: true, checkVisibilityCSS: true }) &&
          rect.width > 0 && rect.height > 0 && rect.right > 0 && rect.bottom > 0 &&
          rect.left < innerWidth && rect.top < innerHeight;
      }
      const { scrollWidth, clientWidth } = document.documentElement;
      return { expected, actual: normalize(heading.innerText), inBody: normalize(document.body.innerText).includes(expected),
        visible: visible(document.body) && visible(heading), overflow: scrollWidth - clientWidth };
    }, readFileSync(url, "utf8"));
    assert.ok(layout.visible && layout.inBody, label + ": body and heading must be visible");
    assert.equal(layout.actual, layout.expected, label);
    if (viewport.width === 390) assert.ok(layout.overflow <= 1, label + ": overflow " + layout.overflow + "px");
    if (file === decisions) await assertDecisionPage(page);
    assert.deepEqual(errors, [], label);
  } finally {
    await page.close();
  }
}

const browser = await chromium.launch();
try {
  for (const file of docs) {
    for (const viewport of [{ width: 1440, height: 900 }, { width: 390, height: 844 }]) {
      await check(browser, file, viewport);
    }
  }
  console.log("HTML render check passed for " + docs.length + " docs across 2 viewports.");
} finally {
  await browser.close();
}
