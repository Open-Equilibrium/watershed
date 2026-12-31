function caretOf() {
  const at = document.activeElement;
  if (!at || at === document.body) return null;
  const box = at.getBoundingClientRect();
  if (at.selectionEnd == null) return [box.left, box.top, box.height];
  const style = getComputedStyle(at), twin = document.createElement('liquid-twin');
  for (const name of ['font', 'letterSpacing', 'padding', 'border', 'lineHeight', 'textTransform', 'boxSizing']) twin.style[name] = style[name];
  Object.assign(twin.style, { position: 'absolute', visibility: 'hidden', whiteSpace: at.localName === 'textarea' ? 'pre-wrap' : 'pre', width: at.localName === 'textarea' ? style.width : 'auto', left: 0, top: 0 });
  const mark = document.createElement('liquid-twin');
  twin.append(at.value.slice(0, at.selectionEnd), mark);
  document.body.append(twin);
  const to = mark.getBoundingClientRect(), from = twin.getBoundingClientRect(), high = parseFloat(style.fontSize) * 1.3;
  twin.remove();
  return [box.left + to.left - from.left - at.scrollLeft, box.top + (at.localName === 'textarea' ? to.top - from.top : (box.height - high) / 2), high];
}
function chosenText() {
  const at = document.activeElement;
  if (at && typeof at.selectionStart === 'number') return at.value.slice(at.selectionStart, at.selectionEnd);
  return String(getSelection());
}
const SPOKEN = 'a[href], button, input, select, textarea, summary, h1, h2, h3, h4, h5, h6, p, li, td, th, dt, dd, label, legend, figcaption, output, [role], [aria-label]';
function spokenOf() {
  const list = [];
  for (const [at, dom] of [...document.querySelectorAll(SPOKEN)].entries()) {
    const box = dom.getBoundingClientRect();
    if (box.width < 1 || box.height < 1 || getComputedStyle(dom).visibility !== 'visible' || dom.closest('[aria-hidden=true]')) continue;
    const tag = dom.localName, field = ['input', 'select', 'textarea'].includes(tag);
    if (tag === 'label' && dom.control) continue;
    if (!field && dom.querySelector(SPOKEN) && !dom.hasAttribute('aria-label')) continue;
    const name = dom.getAttribute('aria-label') ?? (field ? [...dom.labels ?? []].map(one => (one.querySelector('span') ?? one).textContent).join(' ') : dom.textContent);
    const ticks = dom.type === 'checkbox' || dom.type === 'radio';
    const role = dom.getAttribute('role') ?? (ticks ? 'tick' : field ? 'field' : tag === 'button' || tag === 'summary' ? 'button' : tag === 'a' ? 'link' : /^h\d$/.test(tag) ? 'heading' : 'text');
    if (!name.trim() && role === 'text') continue;
    list.push({ at, role, name: name.trim(), value: field && !ticks ? dom.value : null, checked: ticks ? dom.checked : null, press: ['button', 'link', 'tick'].includes(role), x: box.left, y: box.top, w: box.width, h: box.height });
  }
  return list;
}
function pressOf(at) { document.querySelectorAll(SPOKEN)[at]?.click(); }
Object.assign(globalThis, { caretOf, chosenText, SPOKEN, spokenOf, pressOf });
