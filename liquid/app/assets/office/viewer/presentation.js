import { PreviewError } from './failure.js';
import { element, openPages } from './pages.js';
import { present } from './vector_pictures.js';
import { createWorkerClient } from './worker_calls.js';
export function start({ bytes, view, worker, tell }) {
  const engine = createWorkerClient(worker());
  let pages;
  let slides = [];
  const fail = (cause) => {
    engine.close();
    tell({ type: 'failed', code: cause.code ?? 'office-render' });
  };
  const place = (page) => tell({ type: 'slide', page, count: slides.length });
  const paint = async (index, canvas, scale, signal, cover, again = false) => {
    const density = (window.devicePixelRatio || 1) * scale;
    const result = await engine.call('paint', { index, density }, { key: `slide:${index}`, signal });
    if (signal.aborted || result.kind === 'cancelled') return result.bitmap?.close();
    cover(result.kind === 'failed');
    if (result.kind === 'failed') return;
    await present(engine, canvas, result, signal, !again && (() => paint(index, canvas, scale, signal, cover, true)));
  };
  const cover = (index, failed) => [
    ...(slides[index].hidden ? [element('div', { class: 'faded' })] : []),
    ...(failed ? [element('p', { role: 'status', class: 'undrawn' }, 'This slide could not be drawn.')] : []),
  ];
  const footer = (index) => {
    const { hidden, notes } = slides[index];
    if (!hidden && !notes) return [];
    return [
      element(
        'div',
        { class: 'slide-notes' },
        ...(hidden ? [element('p', {}, 'Hidden slide')] : []),
        ...(notes ? [element('p', { role: 'note', 'aria-label': 'Speaker notes' }, notes)] : []),
      ),
    ];
  };
  const source = bytes.slice().buffer;
  engine
    .call('open', { bytes: source, view }, { transfer: [source] })
    .then((opened) => {
      if (opened.length === 0 || opened.length > 500) throw new PreviewError('presentation-slides');
      slides = opened;
      pages = openPages({ paint, kind: 'slide', cover, footer, onPage: place, onError: fail });
      pages.show(slides);
      place(0);
    })
    .catch(fail);
  return {
    select: (index) => {
      if (!pages || index < 0 || index >= slides.length) return;
      place(index);
      pages.go(index);
    },
  };
}
