const margin = 48;
const element = (name, attributes = {}, ...children) => {
  const made = document.createElement(name);
  for (const [key, value] of Object.entries(attributes)) made.setAttribute(key, value);
  made.append(...children);
  return made;
};
export function openPages({ paint, kind, cover, footer, onPage, onError }) {
  const list = element('div', { class: 'page-list' });
  const root = element(
    'div',
    { class: 'pages', tabindex: '0', 'aria-keyshortcuts': 'Space Shift+Space' },
    list,
  );
  document.body.replaceChildren(root);
  const rows = [];
  let pages = [];
  let width = root.clientWidth;
  let raster = width;
  let ratio = window.devicePixelRatio || 1;
  let settle;
  let mounting;
  let pending;
  let jumped;
  const fit = (page, available) => Math.min(1, Math.max(0, available - margin) / page.width);
  const dress = (row, index) => {
    const page = pages[index];
    const scale = fit(page, width);
    row.outer.style.width = `${page.width * scale}px`;
    row.sheet.style.width = `${page.width * scale}px`;
    row.sheet.style.height = `${page.height * scale}px`;
    row.sheet.style.background = page.background ?? '#fff';
  };
  const clothe = (row, index, failed = false) => {
    const page = row.near ? pages[index] : undefined;
    if (row.clothed === page && row.failed === failed) return;
    row.clothed = page;
    row.failed = failed;
    row.cover.replaceChildren(...((page && cover?.(index, failed)) ?? []));
  };
  const draw = (row, index) => {
    const page = pages[index];
    const scale = fit(page, raster);
    const wanted = row.near && scale > 0 ? `${scale}:${ratio}` : '';
    clothe(row, index);
    if (row.wanted === wanted && row.page === page) return;
    row.wanted = wanted;
    row.page = page;
    row.painting?.abort();
    if (!row.near) {
      row.canvas.width = 0;
      row.canvas.height = 0;
    }
    if (!wanted) return;
    const controller = new AbortController();
    row.painting = controller;
    paint(index, row.canvas, scale, controller.signal, (failed) => clothe(row, index, failed)).catch(
      (cause) => {
        if (!controller.signal.aborted) onError(cause);
      },
    );
  };
  const observer = new IntersectionObserver(
    (entries) => {
      for (const entry of entries) {
        const index = Number(entry.target.dataset.page);
        rows[index].near = entry.isIntersecting;
        draw(rows[index], index);
      }
    },
    { root, rootMargin: '100% 0px' },
  );
  const place = (row, page, y) => {
    const before = root.scrollTop;
    root.scrollTo({ top: row.sheet.offsetTop + y * fit(page, width) - 24 });
    if (root.scrollTop !== before) jumped = root.scrollTop;
  };
  const mount = (index) => {
    const canvas = element('canvas', { 'aria-hidden': 'true' });
    const layer = element('div', { class: 'cover' });
    const name = kind === 'slide' ? `Slide ${index + 1}` : `Page ${index + 1}`;
    const sheet = element(
      'div',
      { class: 'page', role: 'group', 'aria-label': name, 'data-page': index },
      canvas,
      layer,
    );
    const outer = element('div', { class: 'page-row' }, sheet, ...(footer?.(index) ?? []));
    const row = { outer, sheet, canvas, cover: layer, near: false, failed: false, wanted: '' };
    rows[index] = row;
    dress(row, index);
    list.append(outer);
    observer.observe(sheet);
    if (pending?.index !== index) return;
    const { y, top } = pending;
    pending = undefined;
    if (root.scrollTop === top) place(row, pages[index], y);
  };
  const mountMore = (count) => {
    clearTimeout(mounting);
    const end = Math.min(pages.length, rows.length + count);
    while (rows.length < end) mount(rows.length);
    if (rows.length < pages.length) mounting = setTimeout(() => mountMore(50));
  };
  const resize = new ResizeObserver(([entry]) => {
    width = entry.contentRect.width;
    rows.forEach(dress);
    clearTimeout(settle);
    settle = setTimeout(() => {
      raster = width;
      rows.forEach(draw);
    }, 150);
  });
  resize.observe(root);
  let density;
  const watchDensity = () => {
    density?.removeEventListener('change', changed);
    density = matchMedia(`(resolution: ${ratio}dppx)`);
    density.addEventListener('change', changed);
  };
  const changed = () => {
    ratio = window.devicePixelRatio || 1;
    watchDensity();
    rows.forEach(draw);
  };
  watchDensity();
  const forget = () => {
    pending = undefined;
  };
  for (const kind of ['wheel', 'pointerdown', 'keydown']) root.addEventListener(kind, forget, { passive: true });
  root.addEventListener('scroll', () => {
    const expected = jumped;
    jumped = undefined;
    if (expected !== undefined && Math.abs(root.scrollTop - expected) <= 1) return;
    if (root.scrollHeight > root.clientHeight && root.scrollTop + root.clientHeight >= root.scrollHeight - 1)
      return onPage?.(rows.length - 1);
    const index = rows.findIndex((row) => row.sheet.offsetTop + row.sheet.offsetHeight > root.scrollTop + 24);
    if (index >= 0) onPage?.(index);
  });
  return {
    root,
    show: (next) => {
      pages = next;
      while (rows.length > pages.length) {
        const row = rows.pop();
        row.painting?.abort();
        observer.unobserve(row.sheet);
        row.outer.remove();
      }
      if (pending?.index >= pages.length) pending = undefined;
      rows.forEach((row, index) => {
        dress(row, index);
        draw(row, index);
      });
      mountMore(rows.length ? 50 : 6);
    },
    go: (index, y = 0) => {
      const row = rows[index];
      pending = row ? undefined : { index, y, top: root.scrollTop };
      if (row) place(row, pages[index], y);
    },
  };
}
export { element };
