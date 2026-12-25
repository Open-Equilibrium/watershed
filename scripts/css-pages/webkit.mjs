import { spawn } from "node:child_process";
import { createServer } from "node:http";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { createInterface } from "node:readline";
import { served, stilled } from "./chromium.mjs";

const PREVIEWS = join(import.meta.dirname, "../../liquid/app/assets/previews");
const DRESSED = () => `<style>${readFileSync(join(PREVIEWS, "app_page.css"), "utf8")}</style><script>${readFileSync(join(PREVIEWS, "app_controls.js"), "utf8")}
addEventListener("DOMContentLoaded", () => { const dress = () => dressControls(document.body); new MutationObserver(dress).observe(document.body, { childList: true, subtree: true }); dress(); });</script></head>`;

const HOLD = `globalThis.pinned = [...document.querySelectorAll("*")].filter(element => /fixed|sticky/.test(getComputedStyle(element).position))
  .map(element => [element, element.getBoundingClientRect(), element.style.translate]), 0`;
const KEEP = `pinned.forEach(([element, { left, top }]) => {
  const now = element.getBoundingClientRect();
  if (Math.abs(now.top - top) > 0.05 || Math.abs(now.left - left) > 0.05) element.style.translate = (left - now.left) + "px " + (top - now.top) + "px";
}), 0`;

export async function webkitStage(program, mode, browser) {
  const context = await browser.newContext();
  const stage = { folder: "", theme: "light", faults: [], context };
  const server = createServer(async (request, response) => {
    try {
      const { status = 200, contentType = "text/plain", body } = await stilled(stage, served(stage.folder, new URL(request.url, "http://app.test/")));
      response.writeHead(status, { "content-type": contentType, "cache-control": "no-store" })
        .end(contentType === "text/html" && mode === "zoom" && process.env.DRESSED ? body.replace("</head>", DRESSED) : contentType === "text/css" ? `${body}`.replace(/(\d*\.?\d+)[dsl]?vh\b/g, (_, by) => `${Number(by) * 8}px`) : body);
    } catch (error) {
      stage.faults.push(error.message);
      response.writeHead(500).end();
    }
  });
  await new Promise(done => server.listen(0, "127.0.0.1", done));
  const child = spawn(program, [mode], { stdio: ["pipe", "pipe", "ignore"] });
  const lines = createInterface({ input: child.stdout })[Symbol.asyncIterator]();
  const ask = async job => {
    child.stdin.write(`${JSON.stringify(job)}\n`);
    let timer;
    const late = new Promise((_, failed) => { timer = setTimeout(() => failed(new Error(`late: ${job.do}`)), 30_000); });
    const { value: line } = await Promise.race([lines.next(), late]).finally(() => clearTimeout(timer));
    const { value } = JSON.parse(line);
    if (value?.fault) throw new Error(value.fault);
    return value;
  };
  const evaluate = async (code, given) => {
    const run = typeof code === "function" ? `(${code})(${JSON.stringify(given) ?? ""})` : `(${code})`;
    const value = await ask({ do: "run", code: `const held = await ${run}; return held === undefined ? null : JSON.stringify(held);` });
    return value === null ? undefined : JSON.parse(value);
  };
  let size = null;
  stage.page = {
    evaluate,
    setViewportSize: ({ width, height }) => ask({ do: "size", ...size = { width, height } }),
    emulateMedia: ({ colorScheme }) => ask({ do: "theme", dark: colorScheme === "dark" }),
    goto: () => ask({ do: "goto", url: `http://127.0.0.1:${server.address().port}/` }),
    waitForTimeout: ms => new Promise(done => setTimeout(done, ms)),
    addScriptTag: ({ content }) => evaluate(`(async () => { const url = URL.createObjectURL(new Blob([${JSON.stringify(content.replace(/from "\//g, 'from "ORIGIN/'))}.replaceAll("ORIGIN", location.origin)], { type: "text/javascript" })); await import(url); })()`),
    screenshot: async ({ path, clip }) => {
      await evaluate(HOLD);
      await ask({ do: "size", width: size.width, height: Math.max(size.height, clip.y + clip.height) });
      await stage.page.waitForTimeout(80);
      await evaluate(KEEP);
      await ask({ do: "shot", path, box: [clip.x, clip.y, clip.width, clip.height] });
      await evaluate("pinned.forEach(([element, , before]) => { element.style.translate = before; })");
      await ask({ do: "size", ...size });
    },
  };
  stage.stop = () => { child.kill("SIGKILL"); server.close(); };
  return stage;
}
