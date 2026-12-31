import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { registerHooks } from 'node:module';
import { dirname, join } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { gunzipSync } from 'node:zlib';

const [folder, kind = 'docx'] = process.argv.slice(2);
const assets = new URL('../liquid/app/assets/', import.meta.url);
const plain = gunzipSync(readFileSync(new URL(`office/engine/${kind}.pack`, assets)));
let at = plain.indexOf(10) + 1;
const { names, files } = JSON.parse(plain.subarray(0, at));
for (const [path, length] of files) {
  mkdirSync(dirname(join(folder, path)), { recursive: true });
  writeFileSync(join(folder, path), plain.subarray(at, (at += length)));
}
const held = (path) => pathToFileURL(join(folder, path)).href;
const real = names['@betteroffice/docx/yrs'] && held(names['@betteroffice/docx/yrs']);
const spied = 'spied:session';
registerHooks({
  resolve(name, context, next) {
    if (name === '@betteroffice/docx/yrs' && context.parentURL.startsWith(assets.href)) return { url: spied, shortCircuit: true };
    if (names[name]) return { url: held(names[name]), shortCircuit: true };
    return next(name, context);
  },
  load(url, context, next) {
    if (url === spied) {
      const source = `export * from '${real}'; import { createYrsSession as create } from '${real}';
        export const createYrsSession = async () => self.spy(await create());`;
      return { format: 'module', source, shortCircuit: true };
    }
    if (!url.startsWith(assets.href + 'previews/')) return next(url, { ...context, format: 'module' });
    const source = readFileSync(new URL(url), 'utf8');
    const functions = [...source.matchAll(/^(?:async )?function (\w+)/gm)].map(([, name]) => name);
    return { format: 'module', source: `${source}\nexport { ${functions} };`, shortCircuit: true };
  },
});

const used = new Set();
const asked = new Set();
const replies = new Map();
const offered = [];
let engine;
let receive;
globalThis.self = globalThis;
globalThis.ImageBitmap = class {};
globalThis.Path2D = class {};
let drawn = [];
const draws = { fillText: (text) => drawn.push(text), drawImage: () => drawn.push('[picture]') };
const measured = { width: 10, fontBoundingBoxAscent: 90, fontBoundingBoxDescent: 25 };
globalThis.OffscreenCanvas = class {
  getContext() {
    this.context ??= new Proxy({ canvas: this }, {
      get: (own, name) => own[name] ?? draws[name] ?? (() => (name === 'measureText' ? measured : { data: [], addColorStop() {} })),
      set: () => true,
    });
    return this.context;
  }
  transferToImageBitmap() {
    return kind === 'docx' ? 'pixels' : drawn.splice(0);
  }
};
globalThis.createImageBitmap = async () => ({ width: 1, height: 1, close() {} });
self.fonts = new Set();
globalThis.FontFace = class {
  async load() {
    return this;
  }
};
self.spy = (session) => {
  engine = session;
  for (let own = session; own && own !== Object.prototype; own = Object.getPrototypeOf(own))
    offered.push(...Object.getOwnPropertyNames(own));
  return new Proxy(session, {
    get(target, name) {
      const value = target[name];
      if (typeof value !== 'function') return value;
      return (...input) => {
        used.add(name);
        return value.apply(target, input);
      };
    },
  });
};
self.addEventListener = (_, listener) => (receive = listener);
self.postMessage = (reply) => replies.get(reply.id)(reply);
self.fetch = async (url) => {
  const path = String(url.url ?? url);
  asked.add(path.slice(path.lastIndexOf('/') + 1));
  const font = new URL(`office/fonts/${path.slice(path.lastIndexOf('/') + 1)}`, assets);
  const packed = join(folder, path.replace(new URL('office/', assets).href, ''));
  const file = [fileURLToPath(path), packed].find((one) => existsSync(one)) ?? font;
  return new Response(readFileSync(file), { headers: { 'content-type': path.endsWith('.wasm') ? 'application/wasm' : '' } });
};
let id = 0;
const call = (method, input) =>
  new Promise((resolve) => {
    replies.set(++id, resolve);
    receive({ data: { id, method, input } });
  });

const viewer = { docx: 'document', pptx: 'presentation', xlsx: 'spreadsheet' }[kind];
await import(new URL(`office/viewer/${viewer}_worker.js`, assets));
const bytes = readFileSync(0);
if (kind !== 'docx') {
  const scripts = 'unpack crypt xml external_url workbook word_parts office_lock office_archive'.split(' ');
  const source = scripts.map((name) => readFileSync(new URL(`previews/${name}.js`, assets), 'utf8')).join('\n');
  const prepared = new Function(`${source};return prepareOffice`)()(Uint8Array.from(bytes), kind, null);
  const opened = await call('open', { bytes: Uint8Array.from(prepared.bytes).buffer, view: prepared.view });
  const shown = [];
  if (kind === 'pptx')
    for (const index of opened.value.keys()) shown.push((await call('paint', { index, density: 1 })).value.bitmap);
  else
    for (const { index, name } of opened.value.tabs) {
      await call('show', { sheet: index });
      const frame = await call('frame', { sheet: index, x: 0, y: 0, width: 800, height: 600, ratio: 1 });
      shown.push([name, ...frame.value.bitmap]);
    }
  console.log(JSON.stringify({ shown, asked: [...asked] }));
  process.exit(0);
}
const said = {};
said.open = await call('open', { bytes: Uint8Array.from(bytes).buffer });
const before = engine.encodeState();
do said.layout = await call('layout');
while (said.layout.ok && !said.layout.value.done);
said.paint = await call('paint', { index: 0, scale: 1, ratio: 1 });
said.text = await call('text', { index: 0 });
said.bookmark = await call('bookmark', { name: 'last' });
said.build = await call('build', { index: 0 });
said.vectors = await call('vectors', []);
const answered = [];
for (const name of offered) if ((await call(name, {})).message !== `Unknown method ${name}`) answered.push(name);
const unchanged = Buffer.from(before).equals(engine.encodeState());
console.log(JSON.stringify({ said, used: [...used], asked: [...asked], offered, answered, unchanged }));
process.exit(0);
