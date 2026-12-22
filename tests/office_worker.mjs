import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { registerHooks } from 'node:module';
import { dirname, join } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { gunzipSync } from 'node:zlib';

const [folder] = process.argv.slice(2);
const assets = new URL('../liquid/app/assets/', import.meta.url);
const plain = gunzipSync(readFileSync(new URL('office/engine/docx.pack', assets)));
let at = plain.indexOf(10) + 1;
const { names, files } = JSON.parse(plain.subarray(0, at));
for (const [path, length] of files) {
  mkdirSync(dirname(join(folder, path)), { recursive: true });
  writeFileSync(join(folder, path), plain.subarray(at, (at += length)));
}
const held = (path) => pathToFileURL(join(folder, path)).href;
const real = held(names['@betteroffice/docx/yrs']);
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
    const [, name] = /^(?:async )?function (\w+)[^]*$/m.exec(source.slice(source.lastIndexOf('\nfunction ') + 1));
    return { format: 'module', source: `${source}\nexport { ${name} };`, shortCircuit: true };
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
globalThis.OffscreenCanvas = class {
  getContext() {
    const measured = { width: 10, fontBoundingBoxAscent: 90, fontBoundingBoxDescent: 25 };
    return new Proxy({}, { get: (_, name) => (name === 'measureText' ? () => measured : () => ({ data: [] })), set: () => true });
  }
  transferToImageBitmap() {
    return 'pixels';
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
  const file = existsSync(fileURLToPath(path)) ? fileURLToPath(path) : font;
  return new Response(readFileSync(file), { headers: { 'content-type': path.endsWith('.wasm') ? 'application/wasm' : '' } });
};
let id = 0;
const call = (method, input) =>
  new Promise((resolve) => {
    replies.set(++id, resolve);
    receive({ data: { id, method, input } });
  });

await import(new URL('office/viewer/document_worker.js', assets));
const bytes = readFileSync(0);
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
