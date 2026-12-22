import { cpSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";

const [FRAMES, SOON] = [8, 100];
const FIXED = `const Real = globalThis.Date;
const now = new Real(2026, 4, 14, 10, 24, 0).getTime();
globalThis.Date = class extends Real {
  constructor(...given) { if (given.length > 0) super(...given); else super(now); }
  static now() { return now; }
};
let seed = 20261221;
Math.random = () => {
  seed = (seed + 0x6D2B79F5) | 0;
  let mixed = Math.imul(seed ^ (seed >>> 15), 1 | seed);
  mixed = (mixed + Math.imul(mixed ^ (mixed >>> 7), 61 | mixed)) ^ mixed;
  return ((mixed ^ (mixed >>> 14)) >>> 0) / 4294967296;
};
export {};
`;
const DRAWN = `let [turn, asked, fired] = [0, 0, 0];
const drawing = new Set<unknown>();
const [later, never] = [globalThis.setTimeout, globalThis.clearTimeout];
function soon(run: () => void) {
  const id = later(() => {
    drawing.delete(id);
    run();
  }, 0);
  drawing.add(id);
  return id;
}
function gone(id: number) {
  if (drawing.delete(id)) never(id);
}
Object.assign(globalThis, {
  calmFrame: globalThis.calmFrame ?? globalThis.requestAnimationFrame,
  performance: { now: () => turn * 16 },
  drawing,
  requestAnimationFrame(run: (time: number) => void) {
    return ++asked > ${FRAMES} ? 0 : soon(() => run(++turn * 16));
  },
  cancelAnimationFrame(id: number) {
    if (drawing.has(id)) asked--;
    gone(id);
  },
  setTimeout(run: (...given: unknown[]) => void, ms = 0, ...given: unknown[]) {
    return ms > ${SOON} || ++fired > ${FRAMES} ? 0 : soon(() => run(...given));
  },
  clearTimeout: gone,
  setInterval: () => 0,
  clearInterval: () => {},
});
export {};
`;

export function copied(from, to) {
  rmSync(to, { recursive: true, force: true });
  cpSync(from, to, { recursive: true, filter: path => !path.endsWith(".md") });
  writeFileSync(join(to, "fixed.ts"), FIXED);
  writeFileSync(join(to, "drawn.ts"), DRAWN);
  for (const name of ["app.ts", "ui.tsx"]) {
    writeFileSync(join(to, name), `import "./fixed.ts"; import "liquid:app"; import "./drawn.ts"; ${readFileSync(join(to, name), "utf8")}`);
  }
  for (const name of readdirSync(to, { recursive: true }).filter(name => name.endsWith(".tsx"))) {
    const text = readFileSync(join(to, name), "utf8");
    writeFileSync(join(to, name), text.replace(/(import \{[^}]*?)\buseInterval\b,? ?([^}]*\} from "liquid:app";)/, "$1$2 const useInterval = (..._: unknown[]) => {};"));
  }
}
