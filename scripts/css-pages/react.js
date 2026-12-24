const [TEXT, LIST] = [Symbol("text"), Symbol("list")];
export const Fragment = Symbol("Fragment");
const DRAWING = "http://www.w3.org/2000/svg";
const UNITLESS = new Set(("animationIterationCount aspectRatio borderImageOutset borderImageSlice borderImageWidth boxFlex boxFlexGroup boxOrdinalGroup columnCount columns flex flexGrow flexPositive flexShrink flexNegative flexOrder gridArea gridRow gridRowEnd gridRowSpan gridRowStart gridColumn gridColumnEnd gridColumnSpan gridColumnStart fontWeight lineClamp lineHeight opacity order orphans scale tabSize widows zIndex zoom fillOpacity floodOpacity stopOpacity strokeDasharray strokeDashoffset strokeMiterlimit strokeOpacity strokeWidth MozAnimationIterationCount MozBoxFlex MozBoxFlexGroup MozLineClamp msAnimationIterationCount msFlex msZoom msFlexGrow msFlexNegative msFlexOrder msFlexPositive msFlexShrink msGridColumn msGridColumnSpan msGridRow msGridRowSpan WebkitAnimationIterationCount WebkitBoxFlex WebKitBoxFlexGroup WebkitBoxOrdinalGroup WebkitColumnCount WebkitColumns WebkitFlex WebkitFlexGrow WebkitFlexPositive WebkitFlexShrink WebkitLineClamp").split(" "));
const DASHED = new Set("alignmentBaseline baselineShift clipPath clipRule colorInterpolation colorInterpolationFilters dominantBaseline fillOpacity fillRule floodColor floodOpacity fontFamily fontSize fontStretch fontStyle fontVariant fontWeight imageRendering letterSpacing lightingColor markerEnd markerMid markerStart overflowWrap paintOrder pointerEvents shapeRendering stopColor stopOpacity strokeDasharray strokeDashoffset strokeLinecap strokeLinejoin strokeMiterlimit strokeOpacity strokeWidth textAnchor textDecoration textRendering transformOrigin unicodeBidi vectorEffect wordSpacing writingMode".split(" "));
const NAMES = { className: "class", htmlFor: "for", acceptCharset: "accept-charset", xlinkHref: "xlink:href" };
const YES = new Set("allowFullScreen checked controls default disabled formNoValidate hidden inert loop multiple muted noValidate open playsInline readOnly required reversed selected".split(" "));
const OWN = new Set("children key ref draw animate style autoFocus dangerouslySetInnerHTML defaultValue defaultChecked".split(" "));

let current = null, root = null, waiting = false, pending = [];
const kebab = name => name.startsWith("--") ? name : name.replace(/[A-Z]/g, letter => `-${letter.toLowerCase()}`).replace(/^ms-/, "-ms-");
const listOf = children => Array.isArray(children) ? children : [children];

export function h(type, given, ...children) {
  const { key = null, ...props } = given ?? {};
  if (children.length > 0) props.children = children.length > 1 ? children : children[0];
  return { type, key, props };
}

function drop(held, inside = false) {
  for (const hook of held.hooks) hook.clean?.();
  if (typeof held.props?.ref === "function") held.props.ref(null);
  else if (held.props?.ref && held.dom) held.props.ref.current = null;
  if (held.dom && !inside) held.dom.remove();
  for (const kid of held.kids.values()) drop(kid, inside || held.dom !== null);
}

const nodesOf = held => held.dom ? [held.dom] : [...held.kids.values()].flatMap(nodesOf);

function build(parent, children, drawing) {
  const old = parent.kids;
  parent.kids = new Map();
  listOf(children).forEach((child, index) => {
    if (child === null || child === undefined || typeof child === "boolean") return;
    const element = typeof child !== "object" ? { type: TEXT, key: null, props: { text: `${child}` } }
      : Array.isArray(child) ? { type: LIST, key: null, props: { children: child } } : child;
    if (element.type === undefined) throw new Error("Objects are not valid as a React child");
    const key = element.key === null || element.key === undefined ? index : `$${element.key}`;
    let held = old.get(key);
    if (held?.type !== element.type) held = { type: element.type, props: null, hooks: [], kids: new Map(), dom: null };
    else old.delete(key);
    parent.kids.set(key, held);
    update(held, element.props, drawing);
  });
  for (const held of old.values()) drop(held);
}

function arrange(dom, held) {
  let at = dom.firstChild;
  for (const node of [...held.kids.values()].flatMap(nodesOf)) {
    if (node === at) at = at.nextSibling;
    else dom.insertBefore(node, at);
  }
}

function update(held, props, drawing) {
  const { type } = held;
  const before = held.props;
  held.props = props;
  if (type === TEXT) {
    held.dom ??= document.createTextNode("");
    if (held.dom.data !== props.text) held.dom.data = props.text;
  } else if (typeof type === "string") {
    const shape = drawing || type === "svg";
    held.dom ??= shape ? document.createElementNS(DRAWING, type) : document.createElement(type);
    if (props.dangerouslySetInnerHTML) held.dom.innerHTML = props.dangerouslySetInnerHTML.__html;
    else {
      build(held, type === "textarea" ? [] : props.children, shape && type !== "foreignObject");
      arrange(held.dom, held);
    }
    dress(held.dom, props, before, shape);
    pending.push({ at: 0, run: () => refer(held.dom, props.ref, before?.ref) });
    if (props.draw) pending.push({ at: 2, run: () => draw(held.dom, props.draw) });
  } else if (typeof type === "function") {
    const outer = current;
    current = { held, at: 0 };
    const made = type(props);
    current = outer;
    build(held, made, drawing);
    for (const hook of held.hooks) if (hook.due) pending.push({ at: hook.layout ? 1 : 3, run: () => effect(hook) });
  } else if (type.context) {
    const outer = type.context.value;
    type.context.value = props.value;
    build(held, props.children, drawing);
    type.context.value = outer;
  } else build(held, props.children, drawing);
}

function refer(dom, ref, before) {
  if (ref === before) return;
  if (typeof before === "function") before(null);
  else if (before) before.current = null;
  if (typeof ref === "function") ref(dom);
  else if (ref) ref.current = dom;
}

function effect(hook) {
  const run = hook.due;
  hook.due = null;
  hook.clean?.();
  const clean = run();
  hook.clean = typeof clean === "function" ? clean : null;
}

function dress(dom, props, before, shape) {
  const names = new Set([...Object.keys(before ?? {}), ...Object.keys(props)]);
  for (const name of names) {
    const value = props[name];
    if (OWN.has(name) || typeof value === "function" || (before && Object.is(value, before[name]))) continue;
    if (name === "value" && dom.matches("input, textarea, select")) {
      if (dom.value !== `${value ?? ""}`) dom.value = value ?? "";
      if (dom.localName === "input") dom.setAttribute("value", value ?? "");
      continue;
    }
    if (name === "checked") dom.checked = value === true;
    const known = NAMES[name] ?? (shape && DASHED.has(name) ? kebab(name) : shape || /^(aria|data)-/.test(name) ? name : name.toLowerCase());
    const bare = value === false && !/^(aria|data)-/.test(name);
    if (value === undefined || value === null || bare) dom.removeAttribute(known);
    else dom.setAttribute(known, YES.has(name) ? "" : value);
  }
  if (!before && props.defaultValue !== undefined) dom["defaultValue" in dom ? "defaultValue" : "value"] = props.defaultValue;
  if (!before && props.defaultChecked) dom.checked = true;
  const [old, next] = [before?.style ?? {}, props.style ?? {}];
  for (const name of new Set([...Object.keys(old), ...Object.keys(next)])) {
    const value = next[name];
    const none = value === undefined || value === null || typeof value === "boolean" || value === "";
    const text = typeof value === "number" && value !== 0 && !UNITLESS.has(name) && !name.startsWith("--") ? `${value}px` : `${value}`.trim();
    if (name.startsWith("--")) dom.style.setProperty(name, none ? "" : text);
    else dom.style[name] = none ? "" : text;
  }
}

const sized = new WeakMap();
function draw(canvas, run) {
  const style = getComputedStyle(canvas), sides = ["width", "height"];
  for (const side of sides) {
    const before = sized.get(canvas)?.[side];
    if (before && canvas[side] === before.drawn) canvas[side] = before.own;
    if (before?.pin && canvas.style[side] === before.pin) canvas.style[side] = "";
  }
  const { width, height } = canvas.getBoundingClientRect();
  const [own, laid] = [canvas, style].map(from => sides.map(side => from[side]));
  Object.assign(canvas, { width: width * devicePixelRatio, height: height * devicePixelRatio });
  sized.set(canvas, Object.fromEntries(sides.map((side, at) => {
    const pin = style[side] === laid[at] ? "" : laid[at];
    if (pin) canvas.style[side] = pin;
    return [side, { own: own[at], drawn: canvas[side], pin }];
  })));
  const context = canvas.getContext("2d");
  context.scale(devicePixelRatio, devicePixelRatio);
  const [dark, reduced] = ["(prefers-color-scheme: dark)", "(prefers-reduced-motion: reduce)"].map(query => matchMedia(query).matches);
  run(context, { time: 0, dt: 0, width, height, dark, reduced, style: getComputedStyle(canvas) });
}

function commit() {
  for (let turn = 0; ; turn++) {
    if (turn > 50) throw new Error("Maximum update depth exceeded");
    waiting = false;
    pending = [];
    build(root, h(root.type), false);
    arrange(document.body, root);
    for (const at of [0, 1, 2, 3]) for (const { run } of pending.filter(due => due.at === at)) run();
    if (!waiting) return;
  }
}

function changed() {
  if (waiting) return;
  waiting = true;
  queueMicrotask(() => { if (waiting) commit(); });
}

function hook(make) {
  if (!current) throw new Error("Invalid hook call");
  const { held } = current;
  return held.hooks[current.at++] ??= make();
}
const same = (a, b) => a !== undefined && b !== undefined && a.length === b.length && a.every((value, at) => Object.is(value, b[at]));

export function useReducer(reduce, initial, start) {
  const held = hook(() => {
    const made = { value: start ? start(initial) : initial };
    made.send = action => {
      const next = made.reduce(made.value, action);
      if (Object.is(next, made.value)) return;
      made.value = next;
      changed();
    };
    return made;
  });
  held.reduce = reduce;
  return [held.value, held.send];
}
const next = (held, given) => typeof given === "function" ? given(held) : given;
export const useState = initial => useReducer(next, undefined, () => typeof initial === "function" ? initial() : initial);
export const useRef = initial => hook(() => ({ current: initial }));
export function useMemo(make, deps) {
  const held = hook(() => ({}));
  if (!same(held.deps, deps)) Object.assign(held, { value: make(), deps });
  return held.value;
}
export const useCallback = (run, deps) => useMemo(() => run, deps);
function useAfter(run, deps, layout) {
  const held = hook(() => ({ layout }));
  if (!same(held.deps, deps)) Object.assign(held, { due: run, deps });
}
export const useEffect = (run, deps) => useAfter(run, deps, false);
export const useLayoutEffect = (run, deps) => useAfter(run, deps, true);
export const useInterval = () => void hook(() => ({}));
let ids = 0;
export const useId = () => hook(() => ({ id: `:r${ids++}:` })).id;
export const memo = type => type;
export const forwardRef = render => ({ ref, ...props }) => render(props, ref);
export const useImperativeHandle = (ref, make, deps) => useLayoutEffect(() => refer(make(), ref, null), deps);
export function createContext(value) {
  const context = { value };
  return Object.assign(context, { context, Provider: { context } });
}
export const useContext = context => context.value;

const kind = name => () => ({ kind: name });
export const [text, number, date, checkbox, file, button, connection] = ["text", "number", "date", "checkbox", "file", "button", "connection"].map(kind);
export const select = options => ({ kind: "select", options });
export const formula = formula => ({ kind: "formula", formula });
export const link = target => ({ kind: "link", table: target.name });
export const table = (name, fields) => ({ name, fields });
export const query = run => run;
export const action = (_, run) => run;
export const app = spec => spec;

const tables = new Map();
let spec = {};
const database = {
  table(given) {
    const name = typeof given === "string" ? given : given.name;
    if (!tables.has(name)) tables.set(name, { rows: new Map(), made: 0 });
    const held = tables.get(name), { rows } = held;
    const all = () => [...rows].map(([id, fields]) => ({ id, fields: { ...fields } }));
    return {
      get: id => all().find(row => row.id === id) ?? null,
      list({ filter = {}, sort, start = 0, limit = Infinity } = {}) {
        const found = all().filter(({ fields }) => Object.entries(filter).every(([name, value]) => fields[name] === value));
        const order = (a, b) => a === b ? 0 : (a ?? "") < (b ?? "") ? -1 : 1;
        if (sort) found.sort((a, b) => order(a.fields[sort.field], b.fields[sort.field]) * (sort.desc ? -1 : 1));
        return found.slice(start, start + limit);
      },
      insert(values) {
        const id = `row-${tables.size}-${++held.made}`;
        rows.set(id, { ...values });
        return id;
      },
      update: (id, values) => void Object.assign(rows.get(id), values),
      remove: id => void rows.delete(id),
    };
  },
};
export const useQuery = (name, args) => spec.queries[name](database, args ?? {});
export const useAction = name => async args => {
  const value = spec.actions[name](database, args ?? {});
  changed();
  return value;
};

export function show(component, declared) {
  spec = declared ?? {};
  spec.actions?.seed?.(database, {});
  root = { type: component, hooks: [], kids: new Map(), dom: null };
  commit();
}
