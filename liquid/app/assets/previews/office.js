'use strict';
const OFFICE_HOME = 'https://office.invalid/office/';
const OFFICE_ENGINES = { xlsx: 'spreadsheet', pptx: 'presentation', docx: 'document' };
const OFFICE_IMPORT = /((?:^|[;}\s])(?:import|export)\s*(?:[\w*{}\s,$]+?\s*from\s*)?)(["'])([^"'\n]+)\2/g;
const OFFICE_LATER = /\bimport\(\s*(["'])([^"'\n]+)\1\s*\)/g;
const OFFICE_SHARED = { 'previews/external_url.js': 'externalUrl', 'previews/image_size.js': 'imageSize, measured' };
const OFFICE_FONT = /^fonts(?:-\w+)?\/assets\/([\w-]+\.[ot]tf\.zst)$/;

const officeScript = (text) => URL.createObjectURL(new Blob([text], { type: 'text/javascript' }));

async function officePack(bytes) {
  const plain = new Uint8Array(
    await new Response(new Blob([bytes]).stream().pipeThrough(new DecompressionStream('gzip'))).arrayBuffer(),
  );
  let at = plain.indexOf(10) + 1;
  const { names, files } = JSON.parse(new TextDecoder().decode(plain.subarray(0, at)));
  const held = new Map();
  for (const [path, length] of files) held.set(path, plain.subarray(at, (at += length)));
  return { names, held };
}

function officeModules({ names, held }, ask) {
  const made = new Map();
  const locate = (name, from) =>
    name.startsWith('.') ? new URL(name, OFFICE_HOME + from).href.replace(/^https:\/\/office\.invalid\/(?:office\/)?/, '') : names[name];
  const linked = async (path) => {
    const source = new TextDecoder().decode(held.get(path) ?? (await ask(path)));
    const urls = new Map();
    for (const [, , , name] of source.matchAll(OFFICE_IMPORT)) urls.set(name, link(locate(name, path)));
    for (const [name, url] of urls) urls.set(name, await url);
    const text = source
      .replace(OFFICE_IMPORT, (_, lead, quote, name) => `${lead}${quote}${urls.get(name)}${quote}`)
      .replace(OFFICE_LATER, (_, quote, name) => `officeImport(${JSON.stringify(locate(name, path) ?? null)})`)
      .replaceAll('import.meta.url', JSON.stringify(OFFICE_HOME + path));
    const shared = OFFICE_SHARED[path];
    return officeScript(shared ? `${text}\nexport { ${shared} };` : text);
  };
  function link(path) {
    if (!made.has(path)) made.set(path, linked(path));
    return made.get(path);
  }
  return link;
}

function askThePage(home) {
  const waiting = new Map();
  let next = 0;
  self.addEventListener('message', ({ data }) => {
    if (!('file' in data)) return;
    waiting.get(data.file)?.(data.bytes);
    waiting.delete(data.file);
  });
  const ask = (request) =>
    new Promise((resolve) => {
      waiting.set(++next, resolve);
      self.postMessage({ file: next, ...request });
    });
  self.officeImport = async (module) => import(await ask({ module }));
  self.fetch = async (request) => {
    const url = String(request.url ?? request);
    if (!url.startsWith(home)) throw new TypeError('The preview has no network');
    const bytes = await ask({ path: url.slice(home.length) });
    const type = url.endsWith('.wasm') ? 'application/wasm' : 'application/octet-stream';
    return new Response(bytes, { status: bytes ? 200 : 404, headers: { 'content-type': type } });
  };
}

function startOffice({ kind, bytes, look }, tell) {
  const asked = new Map();
  let viewer = null;

  const ask = (path) => {
    if (!asked.has(path)) {
      asked.set(path, {});
      asked.get(path).file = new Promise((resolve, reject) => Object.assign(asked.get(path), { resolve, reject }));
      tell({ type: 'part', path });
    }
    return asked.get(path).file;
  };
  const part = (path, content) => {
    const { resolve, reject } = asked.get(path);
    if (content === null) reject(Object.assign(new Error(path), { code: 'office-viewer-missing' }));
    else resolve(fromBase64(content));
  };
  const fail = (cause) => tell({ type: 'failed', code: cause.code ?? 'office-render' });

  const present = async ({ bytes, truncated, view }) => {
    tell({ type: 'prepared', truncated });
    const pack = await officePack(await ask(`engine/${kind}.pack`));
    const link = officeModules(pack, ask);
    const name = OFFICE_ENGINES[kind];
    self.officeImport = async (path) => import(path ? await link(path) : 'about:invalid');
    const [page, engine] = await Promise.all([link(`viewer/${name}.js`), link(`viewer/${name}_worker.js`)]);
    const files = officeScript(`(${askThePage})(${JSON.stringify(OFFICE_HOME)});`);
    const entry = officeScript(`import '${files}';import '${engine}';`);
    const worker = () => {
      const made = new Worker(entry, { type: 'module' });
      made.addEventListener('message', async ({ data }) => {
        if (!('file' in data)) return;
        if ('module' in data) {
          made.postMessage({ file: data.file, bytes: data.module ? await link(data.module) : 'about:invalid' });
          return;
        }
        const font = OFFICE_FONT.exec(data.path);
        const file = await (font ? ask(`fonts/${font[1]}`).catch(() => null) : pack.held.get(data.path));
        made.postMessage({ file: data.file, bytes: file?.slice() ?? null });
      });
      return made;
    };
    viewer = (await import(page)).start({ bytes, view, worker, tell });
  };
  const open = (password) => {
    let prepared;
    try {
      prepared = prepareOffice(bytes, kind, password);
    } catch (cause) {
      if (cause.code !== 'password-required' && cause.code !== 'password-incorrect') return fail(cause);
      return tell({ type: 'password', incorrect: cause.code === 'password-incorrect' });
    }
    bytes = null;
    return present(prepared).catch(fail);
  };

  const dress = ({ dark, ...colors }) => {
    const { style } = document.documentElement;
    style.colorScheme = dark ? 'dark' : 'light';
    for (const [part, color] of Object.entries(colors)) style.setProperty(`--${part}`, color);
  };

  dress(look);
  setTimeout(() => open(null));
  return { open, part, dress, follow: () => {}, select: (index) => viewer?.select(index) };
}
