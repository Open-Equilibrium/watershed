'use strict';

function startPdf({ bytes }, tell) {
  window.requestAnimationFrame = callback => queueMicrotask(() => callback(performance.now()));
  let pdf, last, drawFailed;
  const limit = () => { throw new RangeError(); };
  const run = (work) => async (...args) => {
    try {
      tell(await work(...args));
    } catch (error) {
      tell({ type: 'failed', code: error.name === 'PasswordException' ? 'locked' :
        error instanceof RangeError ? 'limit' : 'unreadable' });
    }
  };

  const part = run(async (_, content) => {
    const { held } = await officePack(fromBase64(content));
    const library = await import(officeScript(held.get('build/pdf.min.mjs')));
    const worker = new Worker(officeScript(held.get('build/pdf.worker.min.mjs')), { type: 'module' });
    worker.onerror = () => tell({ type: 'failed' });
    worker.addEventListener('message', ({ data }) => {
      if ((data.stream && data.reason) ||
          (['obj', 'commonobj'].includes(data.action) && data.data.at(-2) === 'Image' && !data.data.at(-1))) {
        drawFailed = true;
      }
    });
    library.GlobalWorkerOptions.workerPort = worker;
    const folders = { cMapUrl: 'cmaps', standardFontDataUrl: 'standard_fonts', wasmUrl: 'wasm' };
    pdf = await library.getDocument({
      data: bytes, enableScripting: false, enableXfa: false, useWorkerFetch: false, disableWorkerRendering: true,
      useSystemFonts: true, stopAtErrors: true, maxImageSize: 40000000, canvasMaxAreaInBytes: 64000000,
      BinaryDataFactory: class {
        async fetch({ kind, filename }) {
          const file = held.get(`${folders[kind]}/${filename}`);
          if (!file) throw new Error();
          return file.slice();
        }
      },
    }).promise;
    bytes = null;
    if (!Number.isInteger(pdf.numPages) || pdf.numPages < 1 || pdf.numPages > 2000) limit();
    const boxes = [];
    for (let at = 1; at <= pdf.numPages; at++) {
      const page = await pdf.getPage(at);
      const [x, y, right, top] = page.view;
      const w = right - x, h = top - y;
      if (![x, y, right, top].every(v => Number.isFinite(v) && Math.abs(v) <= 1000000) ||
          w < 1 || h < 1 || Math.max(w, h) * Math.max(1, page.userUnit) > 14400 ||
          Math.max(w, h) > 20 * Math.min(w, h)) limit();
      boxes.push([x, y, w, h, page.rotate]);
    }
    return { type: 'opened', boxes };
  });

  const draw = run(async (index, width, height) => {
    const page = await pdf.getPage(index + 1);
    const canvas = document.createElement('canvas');
    canvas.width = width;
    canvas.height = height;
    try {
      const viewport = page.getViewport({ scale: width / page.getViewport({ scale: 1 }).width });
      drawFailed = false;
      await page.render({ canvas, viewport, annotationMode: 0 }).promise;
      if (drawFailed) throw new Error();
      const pixels = canvas.getContext('2d').getImageData(0, 0, width, height).data;
      return { type: 'drawn', pixels: toBase64(pixels) };
    } finally {
      canvas.width = canvas.height = 0;
      page.cleanup();
      if (drawFailed) await pdf.cleanup();
    }
  });

  async function textAt(index) {
    if (last?.index === index) return last;
    const page = await pdf.getPage(index + 1);
    const reader = page.streamTextContent().getReader();
    const runs = [];
    let text = '';
    try {
      for (;;) {
        const { value, done } = await reader.read();
        if (done) break;
        for (const item of value.items) {
          if (text.length + item.str.length > 100000 || runs.length >= 10000) limit();
          if (item.str) {
            const [a, b, , , x, y] = item.transform;
            const size = Math.hypot(a, b);
            if (size > 0 && item.width > 0) {
              const rtl = item.dir === 'rtl';
              const dx = a / size, dy = b / size;
              const start = text.length, end = start + item.str.length;
              runs.push({ start, end, x, y, dx, dy, size, width: item.width, rtl });
            }
            text += item.str;
          }
          if (item.hasEOL) text += '\n';
        }
      }
    } catch (error) {
      await reader.cancel(error).catch(() => {});
      throw error;
    } finally {
      reader.releaseLock();
      page.cleanup();
    }
    return last = { index, text, runs, view: page.view };
  }

  function bounds({ runs, view }, start, end) {
    const rects = [];
    for (const r of runs) {
      if (r.start >= end) break;
      if (r.end <= start) continue;
      const at = (offset, h) => {
        const t = (offset - r.start) / (r.end - r.start);
        const s = r.width * (r.rtl ? 1 - t : t);
        return [r.x + r.dx * s - r.dy * h, r.y + r.dy * s + r.dx * h];
      };
      const a = Math.max(start, r.start), b = Math.min(end, r.end);
      const points = [a, b].flatMap(i => [at(i, -.2 * r.size), at(i, .8 * r.size)]);
      const xs = points.map(p => p[0]), ys = points.map(p => p[1]);
      const l = Math.max(view[0], Math.min(...xs)), bottom = Math.max(view[1], Math.min(...ys));
      const right = Math.min(view[2], Math.max(...xs)), top = Math.min(view[3], Math.max(...ys));
      if (l < right && bottom < top) rects.push([l, bottom, right, top]);
    }
    return rects;
  }

  const find = run(async (query) => {
    const matches = [];
    let incomplete = false;
    const needle = query.toLowerCase();
    for (let index = 0; index < pdf.numPages; index++) {
      let page;
      try {
        page = await textAt(index);
      } catch {
        incomplete = true;
        continue;
      }
      const text = page.text.toLowerCase();
      for (let at = 0; needle && (at = text.indexOf(needle, at)) >= 0; at += needle.length) {
        for (const rect of bounds(page, at, at + needle.length)) {
          matches.push([index, ...rect]);
          if (matches.length >= 2000) return { type: 'found', matches, incomplete: true };
        }
      }
    }
    return { type: 'found', matches, incomplete };
  });

  const select = run(async (index, from, to) => {
    const page = await textAt(index);
    const nearest = ([x, y]) => {
      let best = Infinity, offset = 0;
      for (const r of page.runs) {
        const u = x - r.x, v = y - r.y;
        const along = u * r.dx + v * r.dy;
        const clamped = Math.max(0, Math.min(along, r.width));
        const distance = Math.hypot(along - clamped, v * r.dx - u * r.dy - r.size * .3);
        if (distance >= best) continue;
        best = distance;
        const t = clamped / r.width;
        offset = r.start + Math.round((r.rtl ? 1 - t : t) * (r.end - r.start));
      }
      return offset;
    };
    const [a, b] = [nearest(from), nearest(to)].sort((x, y) => x - y);
    const rects = bounds(page, a, b);
    if (rects.length > 2000) limit();
    return { type: 'selected', rects, text: page.text.slice(a, b) };
  });

  tell({ type: 'part', path: 'previews/pdf.pack' });
  return { part, draw, find, select };
}
