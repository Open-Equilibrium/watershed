import { PreviewError } from './failure.js';
import { element, openPages } from './pages.js';
import { rasterize } from './vector_pictures.js';
import { layerFont, lineHeight } from './word_layer.js';
import { createWorkerClient } from './worker_calls.js';
const breaks = { br: () => [element('br')], tab: () => ['\t'] };
export function start({ bytes, worker, tell }) {
  const engine = createWorkerClient(worker());
  const following = { request: 0, pending: undefined, top: undefined };
  let laidOut = false;
  let pages = [];
  let view;
  const fail = (cause) => {
    engine.close();
    tell({ type: 'failed', code: cause.code ?? 'office-render' });
  };
  const paint = async (index, canvas, scale, signal, cover, again = false) => {
    const ratio = window.devicePixelRatio || 1;
    const painted = await engine.call('paint', { index, scale, ratio }, { key: `paint:${index}`, signal });
    engine.call('build', { index: index + 1 }, { key: 'build', signal }).catch(() => undefined);
    if (!painted) return;
    if (signal.aborted) return painted.bitmap.close();
    canvas.width = painted.bitmap.width;
    canvas.height = painted.bitmap.height;
    canvas.getContext('bitmaprenderer').transferFromImageBitmap(painted.bitmap);
    if (again || !painted.vectors.length) return;
    const bitmaps = await Promise.all(painted.vectors.map(rasterize));
    if (signal.aborted) return bitmaps.forEach((value) => value.bitmap?.close());
    const transfer = bitmaps.flatMap((value) => value.bitmap ?? []);
    await engine.call('vectors', bitmaps, { transfer, signal });
    if (!signal.aborted) await paint(index, canvas, scale, signal, cover, true);
  };
  const reach = (target, request) => {
    if (target && request === following.request && view.root.scrollTop === following.top)
      view.go(target.index, target.y);
  };
  const follow = async (link) => {
    if (link.kind === 'external') return tell({ type: 'link', url: link.url });
    const request = ++following.request;
    following.pending = undefined;
    following.top = view.root.scrollTop;
    const find = () => engine.call('bookmark', { name: link.bookmark });
    const complete = laidOut;
    const found = await find();
    if (request !== following.request) return;
    if (!found && !laidOut) following.pending = link.bookmark;
    else reach(found ?? (complete ? undefined : await find()), request);
  };
  const written = (span) => {
    const text = element('span', { dir: span.dir, class: 'written' }, span.text);
    text.style.left = `${span.left * 100}%`;
    text.style.top = `${span.top * 100}%`;
    text.style.fontSize = `${span.size * 100}cqw`;
    text.style.transform = span.transform;
    if (span.title) text.title = span.title;
    if (span.link) {
      const open = () => follow(span.link).catch(fail);
      text.setAttribute('role', 'link');
      text.tabIndex = 0;
      text.addEventListener('click', ({ button }) => {
        if (button === 0 && (getSelection()?.isCollapsed ?? true)) open();
      });
      text.addEventListener('keydown', (event) => {
        if (event.key !== 'Enter') return;
        event.preventDefault();
        open();
      });
    }
    return [text, ...(breaks[span.after]?.() ?? [])];
  };
  const cover = (index) => {
    const layer = element('div', { class: 'text-layer' });
    layer.style.fontFamily = layerFont;
    layer.style.lineHeight = lineHeight;
    engine
      .call('text', { index })
      .then((spans) => layer.append(...spans.flatMap(written)))
      .catch(() => undefined);
    return [layer];
  };
  const show = (next, more) => {
    pages = next;
    view.show(pages);
    tell({ type: 'pages', count: pages.length, more });
  };
  const layOut = async () => {
    let step;
    do step = await engine.call('layout');
    while (!step.done);
    if (step.pages.length > 1000) throw new PreviewError('word-too-many-pages');
    show(step.pages.map((page, index) => (step.kept[index] ? pages[index] : page)), false);
    laidOut = true;
    const { pending, request } = following;
    following.pending = undefined;
    if (pending !== undefined) reach(await engine.call('bookmark', { name: pending }), request);
  };
  const source = bytes.slice().buffer;
  engine
    .call('open', { bytes: source }, { transfer: [source] })
    .then((first) => {
      view = openPages({ paint, kind: 'page', cover, onError: fail });
      view.root.addEventListener('scroll', () => {
        if (view.root.scrollTop === following.top) return;
        following.request++;
        following.pending = undefined;
      });
      laidOut = !first.loading;
      show(first.pages, first.loading);
      if (first.loading) return layOut();
    })
    .catch(fail);
  return { select: () => {} };
}
