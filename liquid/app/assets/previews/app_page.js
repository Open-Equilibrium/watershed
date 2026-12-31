'use strict';
function appPage(options, tell, kept) {
  const DRAWING = 'http://www.w3.org/2000/svg';
  const MATH = new Set(['math', 'mfrac', 'mn', 'mo']);
  const DASHED = new Set('clipPath clipRule colorInterpolationFilters dominantBaseline fillOpacity fillRule floodColor floodOpacity fontFamily fontSize fontWeight letterSpacing markerEnd markerMid markerStart paintOrder shapeRendering stopColor stopOpacity strokeDasharray strokeDashoffset strokeLinecap strokeLinejoin strokeMiterlimit strokeOpacity strokeWidth textAnchor vectorEffect'.split(' '));
  const NAMES = { className: 'class', htmlFor: 'for' };
  const OWN = new Set('key ref style draw animate autoFocus defaultValue defaultChecked checked value open action formAction list multiple suppressHydrationWarning'.split(' '));
  const TAGS = new Set('div span a p h1 h2 h3 h4 h5 h6 hgroup ul ol menu li dl dt dd button input textarea select option optgroup datalist label legend output img br wbr hr strong b em i u s big del ins small sub sup code pre kbd samp var dfn abbr ruby rt rp cite q data mark bdi blockquote section article search header footer main nav aside form figure figcaption fieldset address canvas progress meter time table caption colgroup col thead tbody tfoot tr td th details summary dialog'.split(' '));
  const SHAPES = new Set('svg g path rect circle ellipse line polyline polygon text tspan textPath title desc symbol use clipPath mask defs linearGradient radialGradient stop marker pattern filter feGaussianBlur feOffset feDropShadow feFlood feMerge feMergeNode feComposite feBlend feColorMatrix feMorphology feComponentTransfer feFuncR feFuncG feFuncB feFuncA'.split(' '));
  const TWINS = { onPointerDown: 'onMouseDown', onPointerMove: 'onMouseMove', onPointerUp: 'onMouseUp', onPointerEnter: 'onMouseEnter', onPointerLeave: 'onMouseLeave' };
  const STILL = new Set(['onPointerEnter', 'onPointerLeave', 'onScroll']);
  const KEYS = new Set(['Enter', 'Tab', 'Escape', 'ArrowUp', 'ArrowDown']);
  const TYPED = new Set('text search email url tel password number'.split(' '));
  const PRESSES = 'button, summary, a[href], label, input[type=checkbox], input[type=radio], input[type=submit], input[type=reset], input[type=button]';
  const TABS = 'a[href], button, input, select, textarea, summary, [tabindex]';

  const shown = new WeakMap();
  const pictures = new Map();
  const waiting = new Map();
  const timers = new Map();
  const ended = new Set();
  const hiddenCanvases = new Map();
  let root = null, byId = [], refs = new Map(), sent = new Map(), sheets = null;
  let version = 0, turn = 0, seq = 0, heard = 0, ran = 0, drew = 0, measured = 0, beat = 0;
  let window_ = new Set(), animates = false, looping = false, framing = false, visible = true, composing = false;
  let last = null, clock = 0, area = '', high = 0, view = { top: 0, height: options.height };
  const drawnAt = new Map();
  let pending = new Set();
  if (kept) { ({ clock, ran, drew, turn, beat, measured } = kept); kept.ended.forEach(id => ended.add(id)); }
  const noted = name => { if (options.marks) tell({ type: 'mark', name, at: performance.timeOrigin + performance.now() }); };
  const tidy = value => Number.isFinite(value) ? Math.round(value * 100) / 100 : 0;

  const base = new CSSStyleSheet();
  const guard = side => Object.assign(document.createElement('liquid-edge'), { tabIndex: 0, className: 'liquid-edge', ariaHidden: 'true', side });
  const [first, final] = [guard(true), guard(false)];
  const host = document.createElement('liquid-app');
  host.id = 'liquid-app';
  document.body.append(first, host, final);

  function look({ dark, theme }) {
    const list = Object.entries(theme).map(([name, value]) => `--liquid-${name}: ${value};`).join(' ');
    base.replaceSync(`:root { color-scheme: ${dark ? 'dark' : 'light'}; ${list} }
html { font-family: system-ui; line-height: 1.4; color: var(--liquid-text); background: transparent; overflow: hidden; }
body { margin: 0; --liquid-vh: ${view.height / 100}px; } liquid-edge { display: block; } #liquid-app { display: flow-root; } .liquid-young * { scroll-snap-type: none !important; } .liquid-edge { position: absolute; width: 0; height: 0; outline: none; }`);
  }
  const controls = new CSSStyleSheet();
  controls.replaceSync(CONTROLS);
  document.adoptedStyleSheets = [base, controls];

  const send = (handler, value) => tell({ type: 'send', handler, value: JSON.stringify(value) });
  const control = message => send(0, { ...message, ran, drew });

  function asset(name) {
    if (pictures.has(name)) return pictures.get(name);
    if (!waiting.has(name)) {
      waiting.set(name, []);
      tell({ type: 'asset', name });
    }
    return null;
  }

  function linked(text) {
    return text.replace(/url\(\s*(?:"([^"]*)"|'([^']*)'|([^)"'\s]*))\s*\)/g, (whole, a, b, c) => {
      const name = (a ?? b ?? c).replace(/^\.\//, '');
      if (name.startsWith('data:') || name.startsWith('#')) return whole;
      const known = asset(name);
      return known ? `url("${known}")` : 'url("data:,")';
    });
  }

  const asked = text => {
    const answers = { 'color-scheme': around.dark ? 'dark' : 'light', 'reduced-motion': around.reduced ? 'reduce' : 'no-preference', contrast: around.contrast ? 'more' : 'no-preference' };
    return text.replace(/\(\s*prefers-(color-scheme|reduced-motion|contrast)\s*(?::\s*([\w-]+)\s*)?\)/g, (_, what, wanted) =>
      (wanted ? wanted === answers[what] : answers[what] !== 'no-preference') ? '(min-width: 0px)' : '(max-width: -1px)');
  };
  const high_ = text => text.split(/(@(?:media|container|supports)[^{]*\{)/).map((part, at) => at % 2 ? part
    : part.replace(/(?<![\w#.-])([+-]?(?:\d*\.)?\d+(?:e[+-]?\d+)?)[sld]?(vh|vmin|vmax)\b/gi, (_, count, side) => {
      const by = side.toLowerCase();
      return by === 'vh' ? `calc(${count} * var(--liquid-vh))` : `calc(${count} * ${by.slice(1)}(1vw, var(--liquid-vh)))`;
    })).join('');

  function dress(given) {
    if (given) sheets = given;
    const made = sheets.map(text => {
      const sheet = new CSSStyleSheet();
      sheet.replaceSync(high_(asked(linked(text))));
      return sheet;
    });
    document.adoptedStyleSheets = [base, controls, ...made];
  }

  function attribute(node, name, value) {
    const { dom, shape } = node;
    if (/^on/i.test(name)) return;
    if (name === 'src') {
      const known = asset(`${value}`);
      if (known) dom.setAttribute('src', known);
      return;
    }
    const known = NAMES[name] ?? (shape && DASHED.has(name) ? name.replace(/[A-Z]/g, letter => `-${letter.toLowerCase()}`) : shape || /^(aria|data)-/.test(name) ? name : name.toLowerCase());
    if (value === undefined || value === null || (value === false && !/^(aria|data)-/.test(name))) dom.removeAttribute(known);
    else if (name === 'href' && !shape && !/^(https?:|#)/i.test(value)) dom.removeAttribute(known);
    else dom.setAttribute(known, value === true && !/^(aria|data)-/.test(name) ? '' : value);
  }

  function patch(node, props) {
    const before = node.props;
    node.props = props;
    for (const name of new Set([...Object.keys(before), ...Object.keys(props)])) {
      const value = props[name];
      if (value !== null && typeof value === 'object' && 'handler' in value) continue;
      if (OWN.has(name) || Object.is(value, before[name])) continue;
      attribute(node, name, value);
    }
    const [old, next] = [before.style ?? {}, props.style ?? {}];
    for (const name in old) if (!(name in next)) node.dom.style.removeProperty(name);
    for (const name in next) if (old[name] !== next[name]) node.dom.style.setProperty(name, high_(linked(`${next[name]}`)));
    if (node.tag === 'input' && !('isoWeek' in node.dom.dataset && props.type === 'week') && (props.type ?? 'text') !== node.dom.type) node.dom.type = props.type ?? 'text';
    if (node.tag === 'select') node.dom.multiple = props.multiple === true;
    if (node.tag === 'form') node.dom.noValidate = true;
    if (node.tag === 'option') node.dom.value = props.value ?? node.dom.text;
    if (node.tag === 'progress' || node.tag === 'meter' || node.tag === 'li' || node.tag === 'data') attribute(node, 'value', props.value);
    if (TYPED.has(node.dom.type) && !props.spellCheck) node.dom.spellcheck = false;
  }

  function hold(node) {
    const { dom, now, tag } = node;
    if (!now) return;
    if ('disabled' in dom) dom.disabled = now.disabled === true;
    if (tag === 'details' && dom.open !== (now.open === true)) dom.open = now.open === true;
    if (tag === 'dialog' && dom.open !== (now.open === true)) now.open ? now.modal ? dom.showModal() : dom.show() : dom.close();
    if (tag !== 'input' && tag !== 'textarea' && tag !== 'select') return;
    if (dom.type === 'checkbox' || dom.type === 'radio') {
      dom.checked = now.checked === true;
      dom.indeterminate = now.half === true;
      return;
    }
    if (node.asked > heard || (composing && document.activeElement === dom)) return;
    if (tag === 'select' && dom.multiple) return void [...dom.options].forEach(option => { option.selected = shown.get(option)?.now?.checked === true; });
    const value = `${now.value ?? ''}`;
    if (dom.value === value || (dom.type === 'number' && dom.validity.badInput)) return;
    const [from, to] = document.activeElement === dom && tag !== 'select' && dom.selectionStart !== null ? [dom.selectionStart, dom.selectionEnd] : [];
    dom.value = value;
    if (from !== undefined) dom.setSelectionRange(Math.min(from, value.length), Math.min(to, value.length));
  }

  function made(given, inside) {
    const shape = inside ? given.type !== 'div' && SHAPES.has(given.type) : given.type === 'svg';
    const math = !inside && MATH.has(given.type);
    if (!math && !(shape ? SHAPES : TAGS).has(given.type)) return null;
    const dom = math ? document.createElementNS('http://www.w3.org/1998/Math/MathML', given.type)
      : shape ? document.createElementNS(DRAWING, given.type) : document.createElement(given.type);
    const node = { dom, shape, tag: given.type, props: {}, kids: [], id: 0, skip: 0, asked: 0 };
    shown.set(dom, node);
    return filled(node, given);
  }

  function filled(node, given) {
    if (node.part) return node;
    node.skip = given.id === undefined ? 0 : given.id;
    node.now = given.now;
    if (given.children !== undefined || node.kids.length > 0) {
      const kids = [];
      for (const child of given.children ?? []) {
        if (child === null || typeof child !== 'object') {
          const old = node.kids[kids.length];
          const text = old?.text !== undefined ? old : { text: '', dom: document.createTextNode('') };
          if (text.text !== `${child}`) text.dom.data = text.text = `${child}`;
          kids.push(text);
        } else if (child.same) kids.push(...node.kids.slice(child.same[0], child.same[0] + child.same[1]));
        else if (child.from !== undefined) kids.push(filled(node.kids[child.from], child));
        else if (`${child.type}`.startsWith('::')) kids.push({ part: true, dom: null });
        else kids.push(made(child, node.shape) ?? { part: true, dom: null });
      }
      place(node.dom, kids);
      node.kids = kids;
    }
    patch(node, given.props ?? {});
    return node;
  }

  function place(parent, kids) {
    const kept = new Set(kids.map(({ dom }) => dom));
    for (const child of [...parent.childNodes]) if (!kept.has(child)) child.remove();
    let at = parent.firstChild;
    for (const { dom } of kids) {
      if (!dom) continue;
      if (dom === at) at = at.nextSibling;
      else parent.insertBefore(dom, at);
    }
  }

  function number() {
    let next = 0;
    byId = [];
    refs = new Map();
    const canvases = [];
    const visit = node => {
      if (node.part || node.text !== undefined) return;
      node.id = node.skip === null ? null : next + node.skip;
      if (node.id !== null) {
        next = node.id + 1;
        byId[node.id] = node;
      }
      if (node.props.ref !== undefined) refs.set(node.props.ref, node);
      if (node.props.draw) canvases[node.props.draw.canvas] = node;
      node.kids.forEach(visit);
      hold(node);
    };
    visit(root);
    number.canvases = canvases;
  }

  function take({ tree: given }) {
    if (!root) noted('content arrives');
    const anew = !root;
    const framed = given.type === 'frame';
    const tree = framed ? given.tree : given;
    const css = framed ? given.css : tree.css;
    if (tree) grown(tree);
    if (css) accept(css);
    if (framed && given.canvas !== null) {
      framing = false;
      const node = number.canvases[given.canvas];
      if (node) {
        const pen = node.dom.getContext('2d');
        const [wide, tall] = [node.dom.clientWidth, node.dom.clientHeight].map(side => Math.round(side * devicePixelRatio));
        if (node.dom.width !== wide || node.dom.height !== tall) Object.assign(node.dom, { width: wide, height: tall });
        pen.reset();
        replay(pen, given.draw, devicePixelRatio);
        drawn++;
      }
      pump();
    }
    if (tree) { dressControls(host); mend(); }
    sized();
    if (anew) { noted('content built'); if (options.marks) { host.getBoundingClientRect(); noted('content laid out'); requestAnimationFrame(() => noted('first frame')); } }
  }
  const mend = () => { if (options.rules) mendLayout(host); };
  let drawn = 0;

  function grown(tree) {
    const { css } = tree;
    if (css.turn === null) [ran, drew] = [0, 0];
    if (css.sheets) dress(css.sheets);
    if (tree.since === undefined) {
      root = made(tree, false);
      host.replaceChildren(root.dom);
    } else if (tree.root) filled(root, tree.root);
    version = css.version;
    heard = Math.max(heard, css.heard ?? 0);
    number();
    if (css.whole) seq = Math.max(seq, heard);
    if (tree.since === undefined && kept) back();
    for (const at of number.canvases.keys()) pending.add(at);
    const auto = root.dom.querySelector('[autofocus]');
    if (auto) auto.focus();
  }

  const motions = () => document.getAnimations().filter(({ effect }) => shown.has(effect?.target) && !effect.pseudoElement);
  function keep() {
    const scrolled = [], drawings = [];
    for (const node of byId) if (node && (node.dom.scrollTop || node.dom.scrollLeft)) scrolled.push([node.id, node.tag, node.dom.scrollLeft, node.dom.scrollTop]);
    for (const { id, tag, dom, props } of refs.values()) if (tag === 'canvas' && !props.draw && dom.width * dom.height > 0) drawings.push([id, dom.width, dom.height, dom.toDataURL()]);
    const moving = motions().map(one => [shown.get(one.effect.target).id, one.animationName ?? one.transitionProperty ?? '', one.currentTime]);
    const state = { scrolled, drawings, moving, clock, ran, drew, turn, beat, measured, ended: [...ended] };
    tell({ type: 'kept', state: JSON.stringify(state).length < 4e6 ? state : { ...state, drawings: [] } });
  }
  function back() {
    const { scrolled, drawings, moving } = kept;
    kept = null;
    root.dom.getBoundingClientRect();
    for (const [id, tag, left, top] of scrolled) if (byId[id]?.tag === tag) byId[id].dom.scrollTo({ left, top, behavior: 'instant' });
    for (const [id, name, time] of moving) for (const one of motions()) if (shown.get(one.effect.target).id === id && (one.animationName ?? '') === name) one.currentTime = time;
    for (const [id, width, height, url] of drawings) {
      const dom = byId[id]?.dom;
      if (byId[id]?.tag !== 'canvas') continue;
      Object.assign(dom, { width, height });
      const image = new Image();
      image.onload = () => dom.getContext('2d').drawImage(image, 0, 0);
      image.src = url;
    }
  }
  function settle({ drawn: frames } = {}) {
    const since = performance.now();
    const look = () => {
      const still = !root || waiting.size > 0 || (visible && drawnAt.size < number.canvases.length) || [...host.querySelectorAll('img')].some(one => one.src && !one.complete);
      if (still && performance.now() - since < 1000) return setTimeout(look, 8);
      noted('fonts and pictures ready');
      if (options.quick && !frames) return tell({ type: 'ready' });
      requestAnimationFrame(() => requestAnimationFrame(() => tell({ type: 'ready' })));
    };
    document.fonts.ready.then(look);
  }

  function accept(css) {
    heard = Math.max(heard, css.heard ?? 0);
    window_ = new Set(css.window ?? []);
    clocks(css.timers ?? []);
    for (const [turn, id, width, height, commands] of css.draws ?? []) {
      if (turn <= drew) continue;
      drew = turn;
      let canvas = id < 0 ? hiddenCanvases.get(id) : refs.get(id)?.dom;
      if (id < 0 && !canvas) hiddenCanvases.set(id, canvas = document.createElement('canvas'));
      if (!canvas) continue;
      if (canvas.width !== width || canvas.height !== height) Object.assign(canvas, { width, height });
      replay(canvas.getContext('2d'), commands, 1);
    }
    for (const [seq, then] of answers) {
      if (seq > heard) continue;
      answers.delete(seq);
      then((css.held ?? []).includes(seq));
    }
    if (css.beat === beat) looping = false;
    animates = css.animate === true;
    asks(css.asks ?? []);
    const boxes = fresh();
    const due = css.wait === true && css.render !== measured;
    if (due || boxes.length > 0) {
      measured = css.render;
      control({ op: 'measure', render: css.render, boxes });
    }
    run();
  }

  function asks(list) {
    for (const [turn, id, what, ...rest] of list) {
      if (turn <= ran) continue;
      ran = turn;
      if (what === 'failed') { tell({ type: 'failed', text: `${rest[0]}` }); continue; }
      const dom = refs.get(id)?.dom;
      if (!dom) continue;
      const smooth = value => value === true ? 'smooth' : 'auto';
      if (what === 'focus') dom.focus();
      else if (what === 'blur') dom.blur();
      else if (what === 'select') dom.setSelectionRange(...rest);
      else if (what === 'scroll') dom.scrollTo({ ...rest[0] === null ? {} : { left: rest[0] }, ...rest[1] === null ? {} : { top: rest[1] }, behavior: smooth(rest[2]) });
      else if (what === 'reveal') {
        dom.scrollIntoView({ block: rest[0], inline: rest[1], behavior: smooth(rest[2]) });
        const { top, height } = dom.getBoundingClientRect();
        tell({ type: 'reveal', top, height });
      } else if (what === 'capture') captured = dom;
      else if (what === 'release') captured = null;
      else if (what === 'report') {
        dom.setCustomValidity(rest[0]);
        dom.reportValidity();
      } else if (what === 'picker') dom.showPicker?.();
    }
  }

  function clocks(wanted) {
    const names = new Set(wanted.map(([id]) => id));
    for (const [id, { held }] of timers) if (!names.has(id)) { clearTimeout(held); timers.delete(id); }
    for (const id of ended) if (!names.has(id)) ended.delete(id);
    for (const [id, ms, once] of wanted) if (!timers.has(id) && !ended.has(id)) {
      const timer = { ms, once, held: 0 };
      timers.set(id, timer);
      start(id, timer);
    }
  }
  function start(id, timer) {
    if (!visible) return;
    timer.held = setTimeout(() => {
      if (timer.once) { timers.delete(id); ended.add(id); } else start(id, timer);
      send(id, null);
    }, timer.ms);
  }

  function run() {
    if (run.on || !visible) return;
    if (!animates && !number.canvases?.some(({ props }) => props.animate === true)) return pump();
    run.on = true;
    last = null;
    requestAnimationFrame(tick);
  }
  function tick(now) {
    run.on = false;
    if (!visible) return;
    clock += last === null ? 0 : Math.min((now - last) / 1000, 0.25);
    last = now;
    if (animates && !looping) {
      looping = true;
      control({ op: 'animate', beat: ++beat });
    }
    number.canvases.forEach(({ props }, at) => { if (props.animate === true) pending.add(at); });
    pump();
    if (animates || number.canvases.some(({ props }) => props.animate === true)) {
      run.on = true;
      requestAnimationFrame(tick);
    }
  }
  function pump() {
    if (framing || !visible || pending.size === 0) return;
    const [at] = pending;
    pending.delete(at);
    const node = number.canvases[at];
    if (!node) return pump();
    framing = true;
    const before = drawnAt.get(at) ?? clock;
    drawnAt.set(at, clock);
    control({ op: 'frame', turn: -++turn, canvas: at, frame: { time: clock, dt: clock - before, width: node.dom.clientWidth, height: node.dom.clientHeight } });
  }

  const SETS = [, 'fillStyle', 'strokeStyle', 'lineWidth', 'globalAlpha', 'font', 'textAlign', 'textBaseline', 'lineCap', 'lineJoin', 'shadowBlur', 'shadowColor', 'globalCompositeOperation', 'imageSmoothingEnabled'];
  const CALLS = [['beginPath', 0], ['closePath', 0], ['stroke', 0], ['save', 0], ['restore', 0], ['fillRect', 4], ['strokeRect', 4], ['clearRect', 4], ['rect', 4], ['moveTo', 2], ['lineTo', 2], ['quadraticCurveTo', 4], ['bezierCurveTo', 6], ['translate', 2], ['rotate', 1], ['scale', 2]];
  const RULES = [['fill', 'nonzero'], ['fill', 'evenodd'], ['stroke'], ['clip', 'nonzero'], ['clip', 'evenodd']];
  function paint(pen, value) {
    if (typeof value === 'string') return value;
    const { kind, line, stops } = value;
    const made = kind === 'linear' ? pen.createLinearGradient(...line) : pen.createRadialGradient(...line);
    for (const [at, colour] of stops) made.addColorStop(Math.min(1, Math.max(0, at)), colour);
    return made;
  }
  function replay(pen, list, ratio) {
    pen.setTransform(ratio, 0, 0, ratio, 0, 0);
    let path = null, whole = null;
    const next = count => list.slice(at, at += count);
    let at = 0;
    while (at < list.length) {
      const code = list[at++], to = path ?? pen;
      if (code === 1 || code === 2) pen[SETS[code]] = paint(pen, list[at++]);
      else if (code <= 13) pen[SETS[code]] = code === 13 ? list[at++] !== 0 : list[at++];
      else if (code >= 20 && code <= 35) { const [name, count] = CALLS[code - 20]; (code >= 28 && code <= 32 || code === 21 ? to : pen)[name](...next(count)); }
      else if (code === 40) pen.fill(list[at++] ? 'evenodd' : 'nonzero');
      else if (code === 41) pen.clip();
      else if (code === 42) { const [x, y, r, from, end, back] = next(6); to.arc(x, y, Math.max(0, r), from, end, back !== 0); }
      else if (code === 43) { const [x, y, a, b, turned, from, end, back] = next(8); to.ellipse(x, y, Math.max(0, a), Math.max(0, b), turned, from, end, back !== 0); }
      else if (code === 44) to.roundRect(...next(5));
      else if (code === 45) pen.fillText(...next(3));
      else if (code === 46) pen.strokeText(...next(3));
      else if (code === 47) { const [name, x, y, w, h] = next(5); const held = bitmap(name); if (held) pen.drawImage(held, x, y, w || held.naturalWidth, h || held.naturalHeight); }
      else if (code === 48) pen.setLineDash(list[at++]);
      else if (code === 49) { const [a, b, c, d, e, f] = next(6); pen.setTransform(a * ratio, b * ratio, c * ratio, d * ratio, e * ratio, f * ratio); }
      else if (code === 50) { pen.reset(); pen.setTransform(ratio, 0, 0, ratio, 0, 0); }
      else if (code === 51) next(5);
      else if (code === 52) { whole = new Path2D(); path = new Path2D(); }
      else if (code === 53) { whole.addPath(path, new DOMMatrix(next(6))); path = new Path2D(); }
      else if (code === 54) { const [act, rule] = RULES[list[at++]]; path = null; rule ? pen[act](whole, rule) : pen[act](whole); }
      else if (code === 55) path.addPath(new Path2D(list[at++]));
      else if (code === 56) pen.clip('evenodd');
      else if (code === 57) { const [id, x, y, w, h] = next(5); const held = id < 0 ? hiddenCanvases.get(id) : refs.get(id)?.dom; if (held?.width) pen.drawImage(held, x, y, w || held.width, h || held.height); }
      else throw new Error(`unknown drawing ${code}`);
    }
  }
  const bitmaps = new Map();
  function bitmap(name) {
    if (!bitmaps.has(name)) {
      const image = new Image();
      bitmaps.set(name, image);
      const ready = () => { image.src = pictures.get(name); };
      asset(name) ? ready() : waiting.get(name).push(ready);
    }
    const image = bitmaps.get(name);
    return image.complete && image.naturalWidth > 0 ? image : null;
  }

  function fresh() {
    const changed = [];
    const page = [0, Math.max(0, view.top), tidy(document.documentElement.clientWidth), tidy(host.offsetHeight)];
    const same = (id, box) => { const text = box.join(); const known = sent.get(id) === text; sent.set(id, text); return known; };
    if (!same(0, page)) changed.push([0, ...page]);
    for (const id of [...sent.keys()]) if (id !== 0 && !refs.has(id)) { sent.delete(id); changed.push([id]); }
    for (const [id, { dom, tag }] of refs) {
      const box = dom.getBoundingClientRect(), style = getComputedStyle(dom);
      const [left, top] = [parseFloat(style.paddingLeft) || 0, parseFloat(style.paddingTop) || 0];
      const seen = [Math.max(box.left, 0), Math.max(box.top, view.top), Math.min(box.right, innerWidth), Math.min(box.bottom, view.top + view.height)];
      const values = [box.left, box.top, box.width, box.height, dom.offsetLeft ?? 0, dom.offsetTop ?? 0, dom.offsetWidth ?? box.width, dom.offsetHeight ?? box.height,
        dom.clientLeft, dom.clientTop, dom.clientWidth, dom.clientHeight, dom.scrollLeft, dom.scrollTop, dom.scrollWidth, dom.scrollHeight,
        left, top, dom.clientWidth - left - (parseFloat(style.paddingRight) || 0), dom.clientHeight - top - (parseFloat(style.paddingBottom) || 0),
        ...seen[2] < seen[0] || seen[3] < seen[1] ? [0, 0, -1, -1] : [seen[0], seen[1], seen[2] - seen[0], seen[3] - seen[1]],
        ...tag === 'textarea' ? [dom.scrollHeight, dom.clientHeight] : []].map(tidy);
      if (!same(id, values)) changed.push([id, ...values]);
    }
    return changed;
  }

  const inner = dom => { for (let at = dom.parentElement; at && at !== host; at = at.parentElement) if (/auto|scroll|hidden/.test(getComputedStyle(at).overflow)) return true; return false; };
  let pinned = [];
  const barred = Object.assign(new WeakMap(), { last: 0 });
  function pins() {
    if (pinned.length === 0 && !sheets?.some(text => /fixed|sticky/.test(text)) && !host.querySelector('[style*=fixed], [style*=sticky]')) return;
    const found = [...host.querySelectorAll('*')].filter(dom => /fixed|sticky/.test(getComputedStyle(dom).position));
    for (const [dom, , own] of pinned) own ? dom.style.setProperty('translate', own) : dom.style.removeProperty('translate');
    pinned = found.filter(dom => getComputedStyle(dom).position === 'fixed' || !inner(dom)).map(dom => {
      const style = getComputedStyle(dom), box = dom.getBoundingClientRect();
      const [top, bottom] = [parseFloat(style.top), parseFloat(style.bottom)].map(value => Number.isNaN(value) ? null : value);
      const own = dom.style.translate, [across = '0px', down = '0px'] = style.translate === 'none' ? [] : style.translate.split(' ');
      const moved = (down.endsWith('%') ? parseFloat(down) / 100 * dom.offsetHeight : parseFloat(down)) + (style.transform === 'none' ? 0 : new DOMMatrix(style.transform).f);
      const by = [own, across, down, moved];
      if (style.position === 'fixed') {
        const under = innerHeight - box.bottom < box.top;
        return [dom, () => under ? view.top + view.height - innerHeight : view.top, ...by, { under, high: innerHeight }];
      }
      const room = dom.parentElement.getBoundingClientRect();
      return [dom, () => {
        const down = top === null ? 0 : Math.max(0, Math.min(view.top + top - box.top, room.bottom - box.bottom));
        return down || (bottom === null ? 0 : Math.min(0, Math.max(view.top + view.height - bottom - box.bottom, room.top - box.top)));
      }, ...by, { top, bottom, from: box.top, to: box.bottom, least: room.top, most: room.bottom }];
    });
    if (options.bars) {
      const bars = pinned.map(([dom, , , , , moved, given]) => {
        if (!barred.has(dom)) barred.set(dom, `liquid-bar-${++barred.last}-`);
        dom.classList.add(barred.get(dom));
        dom.style.willChange = 'transform';
        return { mark: barred.get(dom), moved, ...given };
      });
      const text = JSON.stringify(bars);
      if (text !== pins.told) { pins.told = text; tell({ type: 'bars', bars }); }
    }
    hold_();
  }
  const hold_ = () => { for (const [dom, by, , across, down] of pinned) dom.style.translate = `${across} calc(${down} + ${by()}px)`; };

  let changing = false;
  function sized() {
    if (changing) return;
    changing = true;
    queueMicrotask(() => {
      changing = false;
      const tall = Math.ceil(host.getBoundingClientRect().height);
      if (tall !== high) tell({ type: 'height', height: high = tall });
      pins();
      const places = [...host.querySelectorAll('*')].filter(dom => dom.scrollHeight > dom.clientHeight + 1 && /auto|scroll/.test(getComputedStyle(dom).overflowY))
        .map(dom => dom.getBoundingClientRect()).map(({ left, top, width, height }) => [left, top, width, height].map(tidy));
      const text = places.join('|');
      if (text !== area) { area = text; tell({ type: 'areas', places }); }
    });
  }
  new ResizeObserver(() => { sized(); if (refs.size > 0) { const boxes = fresh(); if (boxes.length > 0) control({ op: 'measure', render: measured, boxes }); } }).observe(host);

  const nodeOf = dom => {
    for (let at = dom; at && at !== host; at = at.parentNode) if (shown.has(at)) return shown.get(at);
    return null;
  };
  const handler = (node, on) => node.props[on]?.handler;
  function pathOf(on, node, at) {
    const path = [];
    for (let up = node?.dom; up && up !== host; up = up.parentNode) {
      const held = shown.get(up);
      const id = held && (handler(held, on) ?? handler(held, TWINS[on]));
      if (id !== undefined && id) {
        const box = at && up.getBoundingClientRect();
        path.push(box ? [id, ...[at.clientX - box.left, at.clientY - box.top, box.width, box.height].map(tidy)] : [id]);
      }
      if (STILL.has(on)) break;
    }
    return path;
  }
  const hears = (on, node) => window_.has(on) || pathOf(on, node).length > 0;
  const answers = new Map();
  const held = event => ({ shiftKey: event.shiftKey, metaKey: event.metaKey, ctrlKey: event.ctrlKey, altKey: event.altKey });
  const pointed = event => ({ ...held(event), clientX: event.clientX, clientY: event.clientY, pointerId: event.pointerId ?? 1, pointerType: event.pointerType || 'mouse', button: event.button, buttons: event.buttons });

  function say(steps, { must = false, then = null } = {}) {
    const heard = steps.filter(({ on, node }) => on !== 'onKeyDown' || hears(on, node));
    const heardBy = (heard.length > 0 ? heard : steps).map(({ on, node, at, value = {} }, index) => ({ on, target: node?.id ?? null, path: pathOf(on, node, at), value, ...index > 0 ? { default: true } : {} }));
    if (!must && !heardBy.some(({ path, on }) => path.length > 0 || window_.has(on))) { then?.(false); return; }
    const [{ on, target, path, value }, ...rest] = heardBy;
    const number = ++seq;
    if (then) answers.set(number, then);
    const [[id = 0, ...at] = [0]] = path;
    send(id, { ...path.length === 0 ? { op: 'event', ran, drew } : {}, ...at.length === 4 ? { x: at[0], y: at[1], width: at[2], height: at[3] } : {}, ...value,
      sent: { on, target, version, seq: number, path: path.slice(1), then: rest, boxes: fresh(), reply: must || then !== null } });
    return number;
  }

  const resting = [];
  let captured = null, over = null, moving = null;
  const hear = (name, listener, more) => document.addEventListener(name, listener, more);
  hear('pointerdown', event => {
    const node = nodeOf(event.target);
    if (!node) return;
    if (captured === null && (hears('onPointerMove', node) || hears('onPointerUp', node))) event.target.setPointerCapture?.(event.pointerId);
    say([{ on: 'onPointerDown', node, at: event, value: pointed(event) }]);
  });
  hear('pointerup', event => {
    const node = nodeOf(captured ?? event.target);
    captured = null;
    if (node) say([{ on: 'onPointerUp', node, at: event, value: pointed(event) }]);
  });
  hear('pointercancel', event => { const node = nodeOf(event.target); captured = null; if (node) say([{ on: 'onPointerCancel', node, at: event, value: pointed(event) }]); });
  hear('pointermove', event => {
    const node = nodeOf(captured ?? event.target);
    if (!node || !hears('onPointerMove', node)) return;
    if (!moving) requestAnimationFrame(() => { const { node, event } = moving; moving = null; say([{ on: 'onPointerMove', node, at: event, value: pointed(event) }]); });
    moving = { node, event };
  });
  const chain = node => { const all = []; for (let up = node?.dom; up && up !== host; up = up.parentNode) if (shown.has(up)) all.push(shown.get(up)); return all; };
  function entered(node, event) {
    const [old, next] = [chain(over), chain(node)];
    over = node;
    for (const gone of old) if (!next.includes(gone)) say([{ on: 'onPointerLeave', node: gone, at: event, value: pointed(event) }]);
    for (const come of next.reverse()) if (!old.includes(come)) say([{ on: 'onPointerEnter', node: come, at: event, value: pointed(event) }]);
  }
  hear('pointerover', event => entered(nodeOf(event.target), event));
  document.documentElement.addEventListener('pointerleave', event => entered(null, event));

  hear('click', event => {
    const node = nodeOf(event.target);
    if (!node) return;
    const link = event.target.closest?.('a[href]');
    const acts = event.target.closest?.(PRESSES);
    const field = event.target.matches?.('input, textarea, select') && !acts;
    if (acts) event.preventDefault();
    if (event.target.closest?.('label') && event.target.closest('label') === acts) acts.control?.focus();
    const trusted = event.isTrusted;
    say([{ on: 'onClick', node, at: event, value: pointed(event) }], { must: Boolean(acts), then: refused => {
      if (!refused && link && trusted && /^https?:/i.test(link.getAttribute('href'))) tell({ type: 'visit', href: link.getAttribute('href') });
    } });
    if (field) return;
  });
  hear('dblclick', event => { const node = nodeOf(event.target); if (node) say([{ on: 'onDoubleClick', node, at: event, value: pointed(event) }]); });
  hear('contextmenu', event => { const node = nodeOf(event.target); if (node && hears('onContextMenu', node)) { event.preventDefault(); say([{ on: 'onContextMenu', node, at: event, value: pointed(event) }]); } });
  hear('submit', event => { event.preventDefault(); });
  const marks = dom => { try { return dom.selectionStart === null || dom.selectionStart === undefined ? {} : { from: dom.selectionStart, to: dom.selectionEnd }; } catch { return {}; } };
  hear('compositionstart', () => { composing = true; });
  hear('compositionend', () => { composing = false; });
  hear('input', event => {
    const node = nodeOf(event.target);
    if (!node || node.dom.type === 'checkbox' || node.dom.type === 'radio' || node.dom.type === 'file') return;
    node.dom.setCustomValidity?.('');
    const { dom } = node;
    const value = dom.type === 'select-multiple' ? { values: [...dom.selectedOptions].map(option => option.value) } : { value: dom.value, ...marks(dom) };
    node.asked = say([{ on: 'onInput', node, value }], { must: true });
    sized();
  });
  hear('focusin', event => {
    if (event.target === first || event.target === final) return edge(event.target);
    const node = nodeOf(event.target);
    if (node) say([{ on: 'onFocus', node }]);
    tell({ type: 'focused', kind: event.target.type ?? event.target.localName, field: Boolean(event.target.matches('input, textarea, select')) });
  });
  hear('focusout', event => { const node = nodeOf(event.target); if (node) say([{ on: 'onBlur', node, value: marks(node.dom) }], { must: node.now !== undefined }); });
  document.addEventListener('scroll', event => { const node = nodeOf(event.target); if (node && (hears('onScroll', node) || refs.size > 0)) requestAnimationFrame(() => say([{ on: 'onScroll', node }])); }, true);
  addEventListener('scroll', () => { if (scrollX || scrollY) scrollTo(0, 0); });
  hear('wheel', event => {
    const node = nodeOf(event.target);
    if (node && hears('onWheel', node)) say([{ on: 'onWheel', node, at: event, value: { ...pointed(event), deltaX: event.deltaX, deltaY: event.deltaY } }]);
    if (event.ctrlKey) return event.preventDefault();
    for (let at = event.target; at && at !== document.body; at = at.parentNode) {
      if (at.scrollHeight > at.clientHeight + 1 && /auto|scroll/.test(getComputedStyle(at).overflowY) && (event.deltaY < 0 ? at.scrollTop > 0.5 : at.scrollTop < at.scrollHeight - at.clientHeight - 0.5)) return;
    }
    event.preventDefault();
    tell({ type: 'wheel', by: event.deltaY });
  }, { passive: false });

  const reachable = () => [...host.querySelectorAll(TABS)].filter(dom => dom.tabIndex >= 0 && !dom.disabled && dom.getClientRects().length > 0 && getComputedStyle(dom).visibility === 'visible');
  function move(from, back) {
    const all = reachable().filter(dom => dom.type !== 'radio' || dom.checked || dom === from || !all_(dom));
    const at = all.indexOf(from) + (back ? -1 : 1);
    at < 0 || at >= all.length ? tell({ type: 'leave', back }) : all[at].focus({ focusVisible: true });
  }
  const all_ = dom => dom.name && [...host.querySelectorAll('input[type=radio]')].some(other => other.name === dom.name && other.checked);
  function edge(side) { const back = side === first; side.blur(); tell({ type: 'leave', back }); }
  hear('keydown', event => {
    const dom = event.target === document.body ? null : event.target;
    const node = dom && nodeOf(dom);
    const { key } = event;
    if (event.isComposing || event.keyCode === 229) return;
    const field = node && (node.tag === 'textarea' || (node.tag === 'input' && TYPED.has(dom.type)));
    const step = { on: 'onKeyDown', node, value: { ...held(event), key, code: event.code, repeat: event.repeat, ...node ? marks(dom) : {} } };
    const heardHere = hears('onKeyDown', node);
    if (key === 'Tab') {
      event.preventDefault();
      return void say([step], { then: refused => { if (!refused) move(dom, event.shiftKey); } });
    }
    if (field && key === 'Enter' && node.tag === 'input') {
      event.preventDefault();
      return void say([step, { on: 'onEnter', node }], { must: true });
    }
    if (key === 'Escape') {
      event.preventDefault();
      const layer = node?.dom.closest('dialog[open]') ?? host.querySelector('dialog[open]');
      return void say([step, ...layer ? [{ on: 'onEscape', node: shown.get(layer) }] : []], { must: Boolean(layer), then: refused => { if (!refused && !layer) tell({ type: 'escape' }); } });
    }
    if (!heardHere) return;
    if (field) {
      const waits = KEYS.has(key) && !(node.tag === 'textarea');
      if (waits) event.preventDefault();
      return void say([{ ...step, value: { ...step.value, ...waits ? {} : { fixed: true } } }]);
    }
    const presses = node && node.dom.matches(PRESSES);
    if (presses && (key === ' ' || key === 'Enter')) {
      event.preventDefault();
      return void say([step, { on: 'onClick', node, value: held(event) }], { must: true });
    }
    if (!event.metaKey && !event.ctrlKey && (key.length === 1 || key.startsWith('Arrow')) && node?.tag !== 'select') event.preventDefault();
    say([step]);
  });
  hear('keyup', event => { const node = nodeOf(event.target); say([{ on: 'onKeyUp', node, value: { ...held(event), key: event.key, code: event.code, repeat: false } }]); });
  hear('paste', event => { const node = nodeOf(event.target); if (node && hears('onPaste', node)) say([{ on: 'onPaste', node, value: { text: event.clipboardData.getData('text/plain').slice(0, 1e6) } }]); });
  hear('dragover', event => event.preventDefault());
  hear('drop', event => { if (!event.dataTransfer.types.includes('text/plain') || event.dataTransfer.files.length > 0) event.preventDefault(); });

  let around = options.around;
  function surround() {
    look(around);
    control({ op: 'style', turn: ++turn, version, around: { ...around, containers: {}, hover: [], active: [], focus: null, keyboard: false, everywhere: false, width: innerWidth, height: view.height, ratio: devicePixelRatio } });
  }
  let young = !kept;
  const born = performance.now();
  for (const name of ['pointerdown', 'keydown', 'wheel']) addEventListener(name, () => { young = false; }, { capture: true, passive: true });
  if (options.rules) document.documentElement.removeAttribute('lang');
  if (options.rules && young) {
    host.classList.add('liquid-young');
    setTimeout(() => host.classList.remove('liquid-young'), 400);
  }
  function anew() {
    if (!options.rules || !young || !root || innerHeight === anew.high) return;
    if (performance.now() - born > 1000) return void (young = false);
    anew.high = innerHeight;
    if (host.contains(document.activeElement)) return;
    const scrolled = byId.filter(node => node && (node.dom.scrollTop || node.dom.scrollLeft)).map(({ dom }) => [dom, dom.scrollLeft, dom.scrollTop]);
    host.style.display = 'none';
    host.getBoundingClientRect();
    host.style.display = '';
    host.getBoundingClientRect();
    for (const [dom, left, top] of scrolled) dom.scrollTo({ left: ran > 0 ? left : 0, top: ran > 0 ? top : 0, behavior: 'instant' });
  }
  addEventListener('resize', () => { anew(); if (innerWidth !== surround.wide) { surround.wide = innerWidth; surround(); mend(); } pins(); });
  surround.wide = innerWidth;
  surround();

  return {
    take,
    keep, settle,
    around({ next }) { around = next; surround(); if (sheets) dress(); },
    asset({ name, text: base64, kind }) {
      const bytes = Uint8Array.fromBase64 ? Uint8Array.fromBase64(base64) : Uint8Array.from(atob(base64), letter => letter.charCodeAt(0));
      pictures.set(name, URL.createObjectURL(new Blob([bytes], { type: kind })));
      const due = waiting.get(name) ?? [];
      waiting.delete(name);
      due.forEach(run => run());
      if (sheets?.some(text => text.includes(name))) dress();
      for (const node of byId) if (node?.props.src === name) node.dom.src = pictures.get(name);
    },
    enter({ back }) {
      const all = reachable();
      const to = all.at(back ? -1 : 0);
      to ? to.focus({ focusVisible: true }) : tell({ type: 'leave', back });
    },
    leave() { document.activeElement?.blur?.(); },
    press({ x, y }) {
      const dom = document.elementFromPoint(x, y);
      dom?.closest(TABS)?.focus({ focusVisible: false });
      dom?.click?.();
    },
    slice({ top }) { host.style.translate = `0 ${-top}px`; },
    seen({ seen: next, top, height }) {
      if (height !== view.height) { view = { top, height }; look(around); }
      view = { top, height };
      hold_();
      if (next !== visible) {
        visible = next;
        for (const [id, timer] of timers) { clearTimeout(timer.held); start(id, timer); }
        next ? resting.splice(0).forEach(one => one.play()) : document.getAnimations().forEach(one => { if (one.playState === 'running') { one.pause(); resting.push(one); } });
        run();
      }
    },
    drawn: () => drawn,
  };
}

function appSurface(tell) {
  let page = null;
  return {
    hear(text) {
      const given = JSON.parse(text);
      if (given.what === 'start') {
        page = appPage(given.options, tell, given.kept);
        if (given.options.marks) for (const [name, at] of [['script begins', scriptBegan], ['script ran', scriptRan]]) tell({ type: 'mark', name, at });
        if (given.options.marks) tell({ type: 'mark', name: 'page started', at: performance.timeOrigin + performance.now() });
      }
      else page?.[given.what]?.(given);
    },
    page: () => page,
  };
}
