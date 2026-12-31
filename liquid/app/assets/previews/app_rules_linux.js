const measured = new WeakSet();
let zoomed = false;
function rulesOf(sheets, visit) {
  const walk = rules => { for (const rule of rules) { if (rule.style) visit(rule.style); if (rule.cssRules?.length) walk(rule.cssRules); } };
  for (const sheet of sheets) try { walk(sheet.cssRules); } catch { continue; }
}
function zoomOf(dom) {
  let by = 1;
  for (let one = dom; one; one = one.parentElement) by *= parseFloat(getComputedStyle(one).zoom) || 1;
  return Math.abs(by - 1) < 0.001 ? 1 : by;
}
function mendSheets() {
  const sheets = [...document.styleSheets, ...document.adoptedStyleSheets];
  if (sheets.every(sheet => measured.has(sheet))) return;
  for (const sheet of sheets) measured.add(sheet);
  zoomed = false;
  rulesOf(sheets, style => {
    zoomed ||= !/^(|normal|1|100%)$/.test(style.getPropertyValue('zoom'));
    if (style.columnCount === '1' && /^(auto|)$/.test(style.columnWidth)) style.columnWidth = '100vw';
  });
  if (!zoomed) return;
  const size = parseFloat(getComputedStyle(document.documentElement).fontSize);
  rulesOf(sheets, style => {
    for (const name of [...style]) {
      const value = style.getPropertyValue(name), other = value.replace(/(?<![\w.#-])(-?\d*\.?\d+)rem\b/g, (_, by) => `${by * size}px`);
      if (other !== value) style.setProperty(name, other, style.getPropertyPriority(name));
    }
  });
}
const mended = new Map();
let known = { sheets: [], selectors: {} };
function allBy(property, root) {
  const sheets = [...document.styleSheets, ...document.adoptedStyleSheets];
  const parts = sheets.map(sheet => { try { return sheet.cssRules.length; } catch { return 0; } });
  if (sheets.length !== known.sheets.length || sheets.some((sheet, at) => sheet !== known.sheets[at] || parts[at] !== known.parts[at])) known = { sheets, parts, selectors: {} };
  const all = new Set();
  for (const selector of known.selectors[property] ??= selectorsOf(property, sheets)) try { root.querySelectorAll(selector).forEach(one => all.add(one)); } catch { continue; }
  return [...all];
}
const chosenBy = (property, root) => allBy(property, root).filter(one => one instanceof HTMLElement || one.localName === 'svg');
const drawn = {
  'drop-shadow': held => { const [, tone, x, y, by = '0'] = held.match(/^(.*?)\s*(-?[\d.]+)px (-?[\d.]+)px(?: ([\d.]+)px)?$/) ?? []; return `<feDropShadow dx="${x}" dy="${y}" stdDeviation="${by}" flood-color="${tone}"/>`; },
  blur: held => `<feGaussianBlur stdDeviation="${parseFloat(held)}"/>`,
  saturate: held => `<feColorMatrix type="saturate" values="${held}"/>`,
  grayscale: held => `<feColorMatrix type="saturate" values="${1 - held}"/>`,
  'hue-rotate': held => `<feColorMatrix type="hueRotate" values="${parseFloat(held)}"/>`,
  brightness: held => `<feComponentTransfer>${['R', 'G', 'B'].map(one => `<feFunc${one} type="linear" slope="${held}"/>`).join('')}</feComponentTransfer>`,
};
function mendDrawn(root, set) {
  for (const row of chosenBy('box-shadow', root)) {
    if (row.localName !== 'tr' || row.cells.length === 0) continue;
    const [, tone, x, y] = getComputedStyle(row).boxShadow.match(/^(.*?) (-?[\d.]+)px (-?[\d.]+)px 0px 0px inset$/) ?? [];
    if (!tone) continue;
    for (const cell of parseFloat(y) ? row.cells : [parseFloat(x) > 0 === (getComputedStyle(row).direction === 'ltr') ? row.cells[0] : row.cells[row.cells.length - 1]]) set(cell, 'box-shadow', `inset ${x}px ${y}px 0 ${tone}`);
  }
  for (const text of allBy('transform-box', root)) {
    const style = getComputedStyle(text);
    if (text.localName !== 'text' || style.transform === 'none' || style.transformBox !== 'fill-box') continue;
    const box = text.getBBox(), [x, y] = style.transformOrigin.split(' ').map(parseFloat);
    set(text, 'transform-origin', `${box.x + x}px ${box.y + y}px`);
    set(text, 'transform-box', 'view-box');
    set(text, 'transform', style.transform);
  }
  for (const dom of allBy('text-orientation', root).flatMap(one => [one, ...one.querySelectorAll('*')])) {
    const words = [...dom.childNodes].every(kid => kid.nodeType === 3) ? dom.textContent.trim() : '', style = getComputedStyle(dom);
    if (!words || !/^[\x20-\u02ff]+$/.test(words) || style.textOrientation !== 'upright' || !style.writingMode.startsWith('vertical')) continue;
    const range = document.createRange();
    range.selectNodeContents(dom);
    const given = parseFloat(style.letterSpacing) || 0, more = 1.1 * parseFloat(style.fontSize) + given - range.getBoundingClientRect().height / words.length;
    if (more > 0) set(dom, 'letter-spacing', `${given + more}px`);
  }
  for (const row of chosenBy('position', root)) {
    if (row.localName !== 'tr' || getComputedStyle(row).position !== 'static') continue;
    set(row, 'transform', 'translate(0px)');
    set(row, '--row', `${row.offsetHeight}px`);
  }
  for (const dom of allBy('-webkit-text-stroke', root)) {
    const { paintOrder, textShadow } = getComputedStyle(dom), [, tone, by] = textShadow.match(/^(\S+\(.*?\)) ([^,]*)$/) ?? [];
    if (paintOrder.startsWith('stroke') && tone && set(dom, 'filter', `drop-shadow(${by} ${tone})`)) set(dom, 'text-shadow', 'none');
  }
}
let filters;
function mendFilters(root, set) {
  const parts = allBy('filter', root).filter(one => one instanceof SVGElement && one.ownerSVGElement && one.getBBox).map(one => [one, getComputedStyle(one).filter]);
  const known = parts.map(([dom, look]) => [dom, [...look.matchAll(/([a-z-]+)\(((?:[^()]|\([^()]*\))*)\)/g)]]).filter(([, steps]) => steps.length > 0 && steps.every(([, name]) => drawn[name]));
  if (known.length === 0) return void filters?.replaceChildren();
  filters ??= document.documentElement.appendChild(document.createElementNS('http://www.w3.org/2000/svg', 'svg'));
  filters.style.cssText = 'position: absolute; width: 0; height: 0';
  filters.innerHTML = known.map(([dom, steps], at) => {
    const box = dom.getBBox(), more = 3 * Math.max(...steps.flatMap(([, , held]) => held.match(/[\d.]+(?=px)/g) ?? [0]).map(Number)) + parseFloat(getComputedStyle(dom).strokeWidth) + 2;
    return `<filter id="liquid-filter-${at}" filterUnits="userSpaceOnUse" color-interpolation-filters="sRGB" x="${box.x - more}" y="${box.y - more}" width="${box.width + 2 * more}" height="${box.height + 2 * more}">${steps.map(([, name, held]) => drawn[name](held)).join('')}</filter>`;
  }).join('');
  known.forEach(([dom], at) => set(dom, 'filter', `url("#liquid-filter-${at}")`));
}
function selectorsOf(property, sheets) {
  const found = [`[style*="${property}"]`];
  const walk = (rules, outer) => {
    for (const rule of rules) {
      const given = rule.selectorText;
      const own = !given ? outer : !outer ? given : given.includes('&') ? given.replaceAll('&', `:is(${outer})`) : `:is(${outer}) ${given}`;
      if (rule.style && own && [...rule.style].some(name => name.startsWith(property))) found.push(own);
      if (rule.cssRules?.length) walk(rule.cssRules, own);
    }
  };
  for (const sheet of sheets) try { walk(sheet.cssRules, ''); } catch { continue; }
  return [...new Set(found)];
}
const columned = new ResizeObserver(seen => {
  for (const { target } of seen) {
    const { columns, width } = target.style;
    for (const [name, other, held] of [['columns', 'auto', columns], ['width', '50%', width]]) {
      target.style[name] = other;
      target.getBoundingClientRect();
      target.style[name] = held;
      target.getBoundingClientRect();
    }
  }
});
let cuts;
function cutsLines() {
  if (cuts !== undefined) return cuts;
  const probe = document.body.appendChild(document.createElement('div'));
  probe.style.cssText = 'all: initial; display: block; position: absolute; visibility: hidden; font: 16px/20.5px serif';
  probe.textContent = 'x';
  cuts = probe.getBoundingClientRect().height === 20;
  probe.remove();
  return cuts;
}
function mendLayout(root) {
  mendSheets();
  columned.disconnect();
  for (const [dom, held] of mended) for (const [name, value] of held) if (dom.style.getPropertyValue(name) === value) dom.style.removeProperty(name);
  mended.clear();
  const set = (dom, name, value) => {
    if (dom.style.getPropertyValue(name)) return false;
    dom.style.setProperty(name, value);
    mended.set(dom, [...mended.get(dom) ?? [], [name, dom.style.getPropertyValue(name)]]);
    return true;
  };
  const undo = (dom, name) => { dom.style.removeProperty(name); mended.set(dom, mended.get(dom).filter(([one]) => one !== name)); };
  const auto = (dom, name) => `${dom.computedStyleMap?.().get(name)}` === 'auto';
  const close = (one, two, by = 0.6) => Math.abs(one - two) <= by;

  mendFilters(root, set);
  mendDrawn(root, set);

  if (!CSS.supports('field-sizing', 'content')) for (const text of root.querySelectorAll('textarea')) {
    const style = getComputedStyle(text);
    if (style.resize === 'none' && text.scrollHeight > text.clientHeight + 1 && auto(text, 'height')) set(text, 'height', `${text.scrollHeight + (style.boxSizing === 'border-box' ? text.offsetHeight - text.clientHeight : -parseFloat(style.paddingTop) - parseFloat(style.paddingBottom))}px`);
  }

  const small = [], beside = [];
  if (zoomed) {
    const texts = [...root.querySelectorAll('*')].filter(dom => dom instanceof HTMLElement && [...dom.childNodes].some(kid => kid.nodeType === 3 && kid.data.trim())).map(dom => [dom, zoomOf(dom)]).filter(([, by]) => by < 1);
    const zoomers = [...root.querySelectorAll('*')].filter(dom => getComputedStyle(dom).zoom !== '1').map(dom => [dom, dom.style.zoom]);
    beside.push(...[...root.querySelectorAll('input, select, textarea, img, svg')].map(dom => [dom, zoomOf(dom)]).filter(([, by]) => by < 1));
    for (const [dom] of zoomers) dom.style.zoom = '1';
    for (const [dom, by] of texts) {
      const style = getComputedStyle(dom), size = parseFloat(style.fontSize);
      if (size * by < 9) small.push([dom, by, size, ['top', 'right', 'bottom', 'left'].flatMap(side => [`margin-${side}`, `padding-${side}`]).concat('min-height').map(name => [name, parseFloat(style.getPropertyValue(name))]).filter(([, held]) => held)]);
    }
    for (const [dom, held] of zoomers) dom.style.zoom = held;
  }
  for (const [dom, by, size, sides] of small) {
    if (zoomOf(dom) < 1) set(dom, 'zoom', `${1 / by}`);
    set(dom, 'font-size', `${size * by}px`);
    for (const [name, held] of sides) set(dom, name, `${held * by}px`);
  }
  for (const [dom, by] of beside) if (!close(zoomOf(dom), by, 0.01)) set(dom, 'zoom', `${by / zoomOf(dom)}`);

  const tall = [];
  if (cutsLines()) for (const dom of root.querySelectorAll('*')) {
    if (![...dom.childNodes].some(kid => kid.nodeType === 3 && kid.data.trim())) continue;
    const style = getComputedStyle(dom), line = parseFloat(style.lineHeight), rest = line % 1;
    if (!(rest > 0.01) || /^(inline|contents|none)$/.test(style.display) || !style.writingMode.startsWith('horizontal') || zoomed && zoomOf(dom) !== 1 || dom.matches('button, input, select, textarea, svg *') || !auto(dom, 'height')) continue;
    const inside = dom.clientHeight - parseFloat(style.paddingTop) - parseFloat(style.paddingBottom), count = Math.round(inside / Math.floor(line));
    if (count > 0) tall.push([dom, 'padding-bottom', `${(parseFloat(style.paddingBottom) + count * rest).toFixed(2)}px`]);
  }
  for (const one of tall) set(...one);

  const fitted = chosenBy('height', root).filter(dom => /absolute|fixed/.test(getComputedStyle(dom).position) && `${dom.computedStyleMap?.().get('height')}` === 'fit-content' && !auto(dom, 'top') && !auto(dom, 'bottom'));
  for (const dom of fitted) {
    set(dom, 'height', 'auto');
    if (/^(auto|normal)$/.test(getComputedStyle(dom).alignSelf)) set(dom, 'align-self', 'start');
  }

  const lines = [];
  for (const dom of chosenBy('flex', root)) {
    const parent = dom.parentElement, style = getComputedStyle(dom), basis = style.flexBasis;
    if (!parent || style.flexGrow !== '0' || !/^[\d.]+px$/.test(basis) || !auto(dom, 'width')) continue;
    const around = getComputedStyle(parent);
    if (!around.display.includes('flex') || !around.flexDirection.startsWith('row') || !around.writingMode.startsWith('horizontal')) continue;
    const side = style.boxSizing === 'border-box' ? 0 : ['paddingLeft', 'paddingRight', 'borderLeftWidth', 'borderRightWidth'].reduce((sum, name) => sum + parseFloat(style[name]), 0);
    const wide = dom.offsetWidth - side;
    if (style.flexShrink === '0' ? close(wide, parseFloat(basis)) : wide <= parseFloat(basis) + 0.6) lines.push([dom, style.flexShrink === '0' ? 'width' : 'max-width', basis]);
  }
  for (const one of lines) set(...one);

  for (const dom of root.querySelectorAll('svg[viewBox]')) {
    const { width, height } = dom.viewBox.baseVal, style = getComputedStyle(dom);
    if (dom.parentElement.closest('svg') || !getComputedStyle(dom.parentElement).display.includes('flex') || !auto(dom, 'height') || dom.hasAttribute('height') || !(width > 0 && height > 0)) continue;
    const should = parseFloat(style.width) * height / width;
    if (parseFloat(style.height) < should * 0.95) set(dom, 'height', `${should}px`);
  }

  const cells = [];
  for (const dom of chosenBy('aspect-ratio', root)) {
    const parent = dom.parentElement, style = getComputedStyle(dom);
    const [, wide, high = 1] = style.aspectRatio.match(/([\d.]+)(?:\s*\/\s*([\d.]+))?/) ?? [];
    if (!wide || !parent || !auto(dom, 'height')) continue;
    const kids = [...dom.childNodes].filter(kid => kid.nodeType === 1 || kid.nodeType === 3 && kid.data.trim());
    if (style.minHeight === 'auto' && kids.length > 0 && kids.every(kid => kid.nodeType === 1 && (/absolute|fixed/.test(getComputedStyle(kid).position) || `${kid.computedStyleMap?.().get('height')}`.endsWith('%')))) cells.push([dom, 'min-height', '0px']);
    const around = getComputedStyle(parent);
    if (!around.display.includes('grid') || !auto(dom, 'width')) continue;
    const stretched = style.alignSelf === 'stretch' || style.alignSelf === 'auto' && around.alignItems === 'stretch';
    const free = /^(auto|normal)$/.test(style.justifySelf) && /^(normal|stretch|legacy)$/.test(around.justifyItems);
    if (stretched && free) cells.push([dom, 'justify-self', 'stretch', wide / high]);
  }
  const wide = cells.filter(([dom, name, value]) => set(dom, name, value)).filter(([, name]) => name === 'justify-self');
  const askew = list => list.map(([dom, , , ratio]) => [dom, ratio, dom.offsetWidth / dom.offsetHeight]).filter(([, ratio, now]) => !close(now / ratio, 1, 0.05)).map(([dom]) => dom);
  const low = askew(wide).filter(dom => set(dom, 'align-self', 'start'));
  for (const dom of askew(wide)) for (const name of low.includes(dom) ? ['justify-self', 'align-self'] : ['justify-self']) undo(dom, name);

  for (const [dom, name] of cells) {
    if (name !== 'min-height') continue;
    const style = getComputedStyle(dom), room = dom.clientHeight - parseFloat(style.paddingTop) - parseFloat(style.paddingBottom);
    if ([...dom.children].some(kid => !/absolute|fixed/.test(getComputedStyle(kid).position) && `${kid.computedStyleMap?.().get('height')}` === '100%' && kid.offsetHeight > room + 1)) set(dom, 'height', style.height);
  }

  for (const dom of chosenBy('column', root)) {
    const style = getComputedStyle(dom);
    if (style.columnCount === 'auto' && style.columnWidth === 'auto') continue;
    if (![...dom.children].some(kid => getComputedStyle(kid).columnSpan === 'all')) columned.observe(dom);
    if (style.columnFill === 'auto' || [...dom.childNodes].some(kid => kid.nodeType === 3 && kid.data.trim())) continue;
    const kids = [...dom.children].filter(kid => !/absolute|fixed/.test(getComputedStyle(kid).position) && kid.getClientRects().length > 0);
    const looks = kids.map(kid => getComputedStyle(kid));
    if (kids.length < 2 || !looks.every(look => look.breakInside.startsWith('avoid') && look.columnSpan !== 'all' && look.float === 'none' && !look.display.startsWith('inline'))) continue;
    const room = dom.clientWidth - parseFloat(style.paddingLeft) - parseFloat(style.paddingRight), gap = style.columnGap === 'normal' ? parseFloat(style.fontSize) : parseFloat(style.columnGap);
    const fits = style.columnWidth === 'auto' ? Infinity : Math.max(1, Math.floor((room + gap) / (parseFloat(style.columnWidth) + gap)));
    const count = Math.min(fits, style.columnCount === 'auto' ? Infinity : Number(style.columnCount));
    if (count < 2) continue;
    const sizes = kids.map(kid => kid.offsetHeight);
    const between = looks.map((look, at) => at === 0 ? 0 : Math.max(parseFloat(look.marginTop), parseFloat(looks[at - 1].marginBottom)));
    const starts = most => {
      const found = [];
      let filled = sizes[0];
      for (let at = 1; at < sizes.length; at++) {
        if (filled + between[at] + sizes[at] <= most + 0.01) filled += between[at] + sizes[at];
        else { found.push(at); filled = sizes[at]; }
      }
      return found;
    };
    let [low, high] = [Math.max(...sizes), sizes.reduce((sum, size, at) => sum + size + between[at], 0)];
    for (let turn = 0; turn < 24; turn++) {
      const middle = (low + high) / 2;
      starts(middle).length < count ? high = middle : low = middle;
    }
    for (const at of [...starts(high), kids.length]) {
      set(kids[at - 1], 'margin-bottom', '0px');
      if (at < kids.length) set(kids[at], 'break-before', 'column');
    }
  }
}
