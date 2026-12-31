const mended = new Map();
let known = { sheets: [], selectors: {} };
function chosenBy(property, root) {
  const sheets = [...document.styleSheets, ...document.adoptedStyleSheets];
  const parts = sheets.map(sheet => { try { return sheet.cssRules.length; } catch { return 0; } });
  if (sheets.length !== known.sheets.length || sheets.some((sheet, at) => sheet !== known.sheets[at] || parts[at] !== known.parts[at])) known = { sheets, parts, selectors: {} };
  const all = new Set();
  for (const selector of known.selectors[property] ??= selectorsOf(property, sheets)) try { root.querySelectorAll(selector).forEach(one => all.add(one)); } catch { continue; }
  return [...all].filter(one => one instanceof HTMLElement || one.localName === 'svg');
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
function mendLayout(root) {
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
  for (const [dom, name, , ratio] of wide.map(one => [...one.slice(0, 3), one[3], one[0].offsetWidth / one[0].offsetHeight]).filter(([, , , ratio, now]) => !close(now / ratio, 1, 0.05))) undo(dom, name);

  for (const [dom, name] of cells) {
    if (name !== 'min-height') continue;
    const style = getComputedStyle(dom), room = dom.clientHeight - parseFloat(style.paddingTop) - parseFloat(style.paddingBottom);
    if ([...dom.children].some(kid => !/absolute|fixed/.test(getComputedStyle(kid).position) && `${kid.computedStyleMap?.().get('height')}` === '100%' && kid.offsetHeight > room + 1)) set(dom, 'height', style.height);
  }

  for (const dom of chosenBy('column', root)) {
    const style = getComputedStyle(dom);
    if (style.columnCount === 'auto' && style.columnWidth === 'auto') continue;
    columned.observe(dom);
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
