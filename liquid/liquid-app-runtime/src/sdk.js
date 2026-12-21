const host = globalThis.__liquid_host;
const css = globalThis.__liquid_css;

export const Stack = "Stack", Row = "Row", Card = "Card", Heading = "Heading", Text = "Text", Button = "Button";
export const TextField = "TextField", NumberField = "NumberField", DateField = "DateField", Select = "Select";
export const Checkbox = "Checkbox", Segments = "Segments", Table = "Table", Drawing = "Drawing", Rect = "Rect";
export const Circle = "Circle", Line = "Line", Path = "Path", Label = "Label";
const KIT = new Set([Stack, Row, Card, Heading, Text, Button, TextField, NumberField, DateField, Select, Checkbox,
  Segments, Table, Drawing, Rect, Circle, Line, Path, Label]);

export const Fragment = Symbol.for("liquid.fragment");

const words = (text) => new Set(text.split(" "));
const SHAPES = words("svg g path rect circle ellipse line polyline polygon text defs linearGradient radialGradient stop marker");
const TAGS = words("div span p h1 h2 h3 h4 h5 h6 ul ol li dl dt dd button input textarea select option label img br hr strong b em i u s del small sub sup code pre kbd samp mark cite blockquote section article header footer main nav aside form figure figcaption fieldset address canvas progress meter time");
const HINTS = {
  a: "Apps cannot open addresses; use <button onClick>", table: "use display: grid, or the Table component",
  tr: "use display: grid, or the Table component", td: "use display: grid, or the Table component",
  style: "put CSS in a .css file and import it", link: "import \"./styles.css\" in ui.tsx", script: "import the file in ui.tsx",
  iframe: "Apps cannot show web pages", video: "video is not supported yet; animate with @keyframes or <canvas>",
  audio: "sound is not supported yet", use: "write the shape where you need it", clipPath: "use the CSS property clip-path",
  mask: "use the CSS property mask-image", filter: "use the CSS property filter", pattern: "use a CSS background",
  tspan: "write one <text> for each part", dialog: "use a <div> with position: absolute", details: "use useState and a <button>",
};
const COMMON = words("className style id title role tabIndex key hidden");
const EVENTS = words("onClick onDoubleClick onPointerDown onPointerMove onPointerUp onPointerEnter onPointerLeave onKeyDown onKeyUp onChange onInput onFocus onBlur onWheel onSubmit");
const PROPS = {
  img: words("src alt width height"), canvas: words("width height draw animate"), label: words("htmlFor"), time: words("dateTime"),
  input: words("type value checked placeholder min max step disabled name defaultValue"), option: words("value disabled"),
  textarea: words("value placeholder rows disabled name"), select: words("value disabled name"),
  button: words("disabled type name value"), progress: words("value max"), meter: words("value max min"), ol: words("start"),
};
const SHAPE = words("d x y x1 y1 x2 y2 cx cy r rx ry width height viewBox preserveAspectRatio points transform fill stroke strokeWidth strokeLinecap strokeLinejoin strokeDasharray strokeDashoffset strokeMiterlimit fillOpacity strokeOpacity fillRule clipRule opacity textAnchor dominantBaseline fontSize fontWeight fontFamily letterSpacing offset stopColor stopOpacity gradientUnits gradientTransform spreadMethod fx fy dx dy pathLength vectorEffect xmlns markerStart markerMid markerEnd markerWidth markerHeight markerUnits refX refY orient");
const PROP_HINTS = {
  class: "use className", for: "use htmlFor", onclick: "use onClick", href: "Apps cannot open addresses; use onClick",
  dangerouslySetInnerHTML: "write the elements as TSX", ref: "Apps have no element references; use state, CSS or <canvas draw>",
  onMouseEnter: "use onPointerEnter or :hover", onMouseLeave: "use onPointerLeave or :hover", onMouseDown: "use onPointerDown",
  onMouseMove: "use onPointerMove", onMouseUp: "use onPointerUp", onTouchStart: "use onPointerDown", onPress: "use onClick",
  onScroll: "scrolling runs without App code",
};
const INPUTS = words("text number password search email tel checkbox radio range");
const UNITLESS = words("opacity zIndex flex flexGrow flexShrink order fontWeight lineHeight lineClamp WebkitLineClamp gridRow gridColumn gridRowStart gridRowEnd gridColumnStart gridColumnEnd gridArea aspectRatio scale strokeWidth fillOpacity strokeOpacity animationIterationCount strokeDashoffset strokeDasharray");
const PAINT = words("fill stroke strokeWidth strokeLinecap strokeLinejoin strokeDasharray strokeDashoffset fillOpacity strokeOpacity fillRule opacity textAnchor fontSize fontWeight fontFamily stopColor stopOpacity markerStart markerMid markerEnd");
const checked = new Map();

const kebab = (name) => name.startsWith("--") ? name
  : name.replace(/[A-Z]/g, (letter) => "-" + letter.toLowerCase()).replace(/^(webkit|moz|ms)-/, "-$1-");

function inline(tag, style) {
  if (style === null || typeof style !== "object") throw new Error(`<${tag}> style is an object, for example style={{ color: "red" }}`);
  const made = {};
  for (const [name, value] of Object.entries(style)) {
    if (value === null || value === undefined || value === false) continue;
    const text = typeof value === "number" && value !== 0 && !UNITLESS.has(name) && !name.startsWith("--") ? `${value}px` : `${value}`;
    const key = kebab(name);
    verify(tag, key, text);
    made[key] = text;
  }
  return made;
}

function verify(tag, key, text) {
  const known = `${key}:${text}`;
  if (!checked.has(known)) {
    if (checked.size > 5000) checked.clear();
    checked.set(known, css(key, text));
  }
  const problem = checked.get(known);
  if (problem) throw new Error(`<${tag}> ${problem}`);
}

function painted(type, name, value) {
  const text = name === "fontSize" && !Number.isNaN(Number(value)) ? `${value}px` : `${value}`;
  verify(type, kebab(name), text);
  return text;
}

function element(type, props) {
  const shape = SHAPES.has(type);
  if (!shape && !TAGS.has(type)) throw new Error(`<${type}> is not supported; ${HINTS[type] ?? "use div, span or one of the elements in AUTHORING.md"}`);
  const made = {};
  if (type === "input" && props?.type && !INPUTS.has(props.type)) {
    throw new Error(`<input type="${props.type}"> is not supported; use one of ${[...INPUTS].join(", ")}, or the DateField component`);
  }
  for (const [name, value] of Object.entries(props ?? {})) {
    if (value === undefined || value === null || name === "children") continue;
    const fine = COMMON.has(name) || EVENTS.has(name) || name.startsWith("aria-") || name.startsWith("data-")
      || (shape ? SHAPE.has(name) : PROPS[type]?.has(name));
    if (!fine) throw new Error(`<${type}> has no prop ${name}; ${PROP_HINTS[name] ?? "use className and a stylesheet for its look"}`);
    if (name === "style") made.style = inline(type, value);
    else if (name === "className") made.className = Array.isArray(value) ? value.filter(Boolean).join(" ") : value === false ? "" : `${value}`;
    else if (shape && PAINT.has(name)) made[name] = painted(type, name, value);
    else if (value !== false || name.startsWith("aria-")) made[name] = value;
  }
  return made;
}

export function h(type, props, ...children) {
  if (typeof type !== "string") return { type, props: props ?? {}, children };
  if (!KIT.has(type)) return { type, props: element(type, props), children };
  if (!props || !("className" in props || "style" in props)) return { type, props: props ?? {}, children };
  const { className, style, ...rest } = props;
  if (className) rest.className = `${className}`;
  if (style) rest.style = inline(type, style);
  return { type, props: rest, children };
}

function request(op) {
  const reply = JSON.parse(host(JSON.stringify(op)));
  if (!reply.ok) throw new Error(reply.message);
  return reply.value;
}

const kind = (name) => () => ({ kind: name });
export const text = kind("text"), number = kind("number"), date = kind("date"), checkbox = kind("checkbox");
export const file = kind("file"), button = kind("button"), connection = kind("connection");
export const select = (options) => ({ kind: "select", options: [...options] });
export const formula = (expression) => ({ kind: "formula", formula: expression });
export const link = (target) => ({ kind: "link", table: target.name });
export const table = (name, fields) => ({ name, fields });
export const query = (fn) => ({ fn });
export const action = (spec, fn) => ({ fn, description: spec.description, args: spec.args ?? {} });

const described = (fields) => Object.entries(fields ?? {}).map(([name, spec]) => ({ name, ...spec }));

const database = {
  table(ref) {
    const name = typeof ref === "string" ? ref : ref.name;
    return {
      get: (id) => request({ op: "get", table: name, id }).rows[0] ?? null,
      list: (options = {}) => request({ op: "list", table: name, ...options }).rows,
      insert: (values) => request({ op: "insert", table: name, values }).id,
      update: (id, values) => request({ op: "update", table: name, id, values }),
      remove: (id) => request({ op: "remove", table: name, id }),
    };
  },
};

export function app(spec) {
  const run = (declared) => Object.fromEntries(
    Object.entries(declared ?? {}).map(([name, { fn }]) => [name, (args) => fn(database, args)]));
  const queries = run(spec.queries);
  const declaration = {
    tables: Object.values(spec.tables ?? {}).map(({ name, fields }) => ({ name, fields: described(fields) })),
    connections: Object.keys(spec.connections ?? {}),
    queries: Object.keys(queries),
    actions: Object.entries(spec.actions ?? {}).map(([name, { description, args }]) =>
      ({ name, description, args: described(args) })),
  };
  return { declaration, queries, actions: run(spec.actions) };
}

let view = null;

function current() {
  if (view === null) throw new Error("hooks run only while an App view renders");
  return view;
}

export function useState(initial) {
  const state = current();
  const slot = state.index++;
  if (!(slot in state.values)) state.values[slot] = typeof initial === "function" ? initial() : initial;
  const set = (next) => {
    const value = typeof next === "function" ? next(state.values[slot]) : next;
    if (Object.is(value, state.values[slot])) return;
    state.values[slot] = value;
    state.dirty = true;
  };
  return [state.values[slot], set];
}

export function useRef(initial) {
  const state = current();
  const slot = state.index++;
  if (!(slot in state.values)) state.values[slot] = { current: initial };
  return state.values[slot];
}

export function useMemo(make, deps) {
  const held = useRef(null);
  if (!held.current || !same(held.current.deps, deps)) held.current = { deps, value: make() };
  return held.current.value;
}

export function useEffect(run, deps) {
  const held = useRef(null);
  const state = current();
  if (held.current && same(held.current.deps, deps)) return;
  state.effects.push(() => {
    held.current?.clean?.();
    const clean = run();
    held.current = { deps, clean: typeof clean === "function" ? clean : null };
  });
}

export function useInterval(run, ms) {
  const state = current();
  if (typeof ms !== "number" || !(ms >= 50)) {
    if (ms === null) return;
    throw new Error("useInterval takes 50 milliseconds or more, or null to stop; for motion use @keyframes or <canvas draw>");
  }
  state.handlers.set(++state.handlerCount, { fn: run, timer: true });
  state.timers.push([state.handlerCount, ms]);
}

const same = (a, b) => Array.isArray(a) && Array.isArray(b) && a.length === b.length && a.every((value, at) => Object.is(value, b[at]));

export function useQuery(name, args) {
  const state = current();
  const slot = state.index++;
  const key = JSON.stringify([name, args ?? null]);
  let entry = state.queries[slot];
  if (!entry || entry.key !== key) {
    const answer = request({ op: "watch", slot, name, args: args ?? null });
    entry = state.queries[slot] = { key, value: answer.pending ? undefined : answer.value, error: null };
  }
  if (entry.error !== null) throw new Error(entry.error);
  return entry.value;
}

export function useAction(name) {
  current();
  return async (args) => request({ op: "action", name, args: args ?? {} });
}

function encode(children, state, out) {
  for (const child of children) {
    if (child === null || child === undefined || typeof child === "boolean") continue;
    if (Array.isArray(child)) encode(child, state, out);
    else if (typeof child !== "object") out.push(child);
    else if (child.type === Fragment) encode(child.children, state, out);
    else if (typeof child.type === "function") encode([child.type({ ...child.props, children: child.children })], state, out);
    else {
      const free = !KIT.has(child.type);
      if (free) state.free = true;
      const props = Object.fromEntries(Object.entries(child.props).map(([key, value]) => {
        if (typeof value !== "function") return [key, value];
        if (key === "draw") return [key, { canvas: state.canvases.push(value) - 1 }];
        state.handlers.set(++state.handlerCount, free ? { fn: value, event: key } : { fn: value });
        return [key, { handler: state.handlerCount }];
      }));
      out.push({ type: child.type, props, children: encode(child.children, state, []) });
    }
  }
  return out;
}

function render() {
  for (let turn = 0; ; turn++) {
    if (turn > 25) throw new Error("an effect sets state on every render; give useEffect its dependencies");
    const past = [view.handlers, ...(view.past ?? [])].filter(Boolean).slice(0, 4);
    Object.assign(view, { past, index: 0, handlers: new Map(), canvases: [], timers: [], effects: [], dirty: false });
    const root = encode([view.component()], view, []);
    if (root.length !== 1 || typeof root[0] !== "object") throw new Error("a view renders exactly one root element");
    for (const effect of view.effects) effect();
    if (view.dirty) continue;
    if (view.timers.length > 0) root[0].timers = view.timers;
    return root[0];
  }
}

function event(name, value) {
  const given = value !== null && typeof value === "object" ? value : { value };
  const { value: held, checked } = given;
  return {
    type: name.slice(2).toLowerCase(), ...given, target: { value: held, checked }, currentTarget: { value: held, checked },
    preventDefault() {}, stopPropagation() {},
  };
}

const round = (value) => typeof value === "number" ? Math.round(value * 100) / 100 : value;

class Gradient {
  constructor(kind, line) { this.kind = kind; this.line = line.map(round); this.stops = []; }
  addColorStop(at, colour) { this.stops.push([at, colour]); }
}

class Drawing2D {
  constructor(width, height) {
    this.width = width;
    this.height = height;
    this.out = [];
    for (const setter of SETTERS) this["_" + setter] = undefined;
    Object.seal(this);
  }
  createLinearGradient(...line) { return new Gradient("linear", line); }
  createRadialGradient(...line) { return new Gradient("radial", line); }
  createConicGradient() { throw new Error("createConicGradient is not supported; use createRadialGradient"); }
  measureText() { throw new Error("measureText is not supported; place text with textAlign and textBaseline"); }
  getImageData() { throw new Error("getImageData is not supported; Apps cannot read pixels"); }
  putImageData() { throw new Error("putImageData is not supported; use fillRect"); }
}
const SETTERS = ["fillStyle", "strokeStyle", "lineWidth", "globalAlpha", "font", "textAlign", "textBaseline", "lineCap", "lineJoin", "shadowBlur", "shadowColor", "globalCompositeOperation"];
const MISSING = {
  filter: "use the CSS property filter on the canvas", shadowOffsetX: "draw the shadow as its own shape",
  shadowOffsetY: "draw the shadow as its own shape", lineDashOffset: "start the line elsewhere",
  miterLimit: "use lineJoin", imageSmoothingEnabled: "draw at the size of the picture",
  letterSpacing: "draw each letter", direction: "use textAlign",
};
for (const [name, hint] of Object.entries(MISSING)) {
  Object.defineProperty(Drawing2D.prototype, name, {
    set() { throw new Error(`the canvas has no ${name}; ${hint}`); },
  });
}
SETTERS.forEach((name, at) => {
  Object.defineProperty(Drawing2D.prototype, name, {
    get() { return this["_" + name]; },
    set(value) {
      if (this["_" + name] === value && !(value instanceof Gradient)) return;
      this["_" + name] = value;
      this.out.push(at + 1, value instanceof Gradient ? { kind: value.kind, line: value.line, stops: value.stops } : round(value));
    },
  });
});
const CALLS = {
  beginPath: 0, closePath: 0, stroke: 0, save: 0, restore: 0, fillRect: 4, strokeRect: 4, clearRect: 4, rect: 4, moveTo: 2, lineTo: 2,
  quadraticCurveTo: 4, bezierCurveTo: 6, translate: 2, rotate: 1, scale: 2,
};
Object.entries(CALLS).forEach(([name, count], at) => {
  Drawing2D.prototype[name] = function (...args) {
    if (args.length < count) throw new Error(`${name}() takes ${count} numbers`);
    this.out.push(at + 20);
    for (let index = 0; index < count; index++) this.out.push(name === "rotate" || name === "scale" ? args[index] : round(args[index]));
    if (name === "restore" || name === "save") for (const setter of SETTERS) this["_" + setter] = undefined;
  };
});
Object.assign(Drawing2D.prototype, {
  fill(rule) { this.out.push(40, rule === "evenodd" ? 1 : 0); },
  clip() { this.out.push(41); },
  arc(x, y, r, from, to, back) { this.out.push(42, round(x), round(y), round(r), from, to, back ? 1 : 0); },
  ellipse(x, y, rx, ry, turn, from, to, back) { this.out.push(43, round(x), round(y), round(rx), round(ry), turn, from, to, back ? 1 : 0); },
  roundRect(x, y, w, h, r) { this.out.push(44, round(x), round(y), round(w), round(h), round(Array.isArray(r) ? r[0] : r ?? 0)); },
  fillText(text, x, y, most) {
    if (most !== undefined) throw new Error("fillText takes text, x and y; choose a smaller font instead of a width");
   this.out.push(45, `${text}`, round(x), round(y));
  },
  strokeText(text, x, y) { this.out.push(46, `${text}`, round(x), round(y)); },
  drawImage(image, x, y, w, h, ...rest) {
    if (rest.length > 0) throw new Error("drawImage takes image, x, y, width, height; put one picture in each file");
    this.out.push(47, image, round(x), round(y), round(w ?? 0), round(h ?? 0));
  },
  setLineDash(dashes) { this.out.push(48, dashes.map(round)); },
  setTransform(a, b, c, d, e, f) { this.out.push(49, a, b, c, d, e, f); },
  resetTransform() { this.out.push(49, 1, 0, 0, 1, 0, 0); },
});

function entry(slot) {
  const found = current().queries[slot];
  if (!found) throw new Error(`the view has no query at slot ${slot}`);
  return found;
}

globalThis.__liquid_view = {
  mount(component) {
    view = { component, values: [], queries: [], handlerCount: 0, free: false };
    return render();
  },
  async dispatch(handler, value) {
    const older = view?.free ? view.past.find((handlers) => handlers.has(handler)) : null;
    const held = view?.handlers.get(handler) ?? older?.get(handler);
    if (!held) {
      if (view?.free) return { type: "same" };
      throw new Error(`the view has no handler ${handler}`);
    }
    await held.fn(held.event ? event(held.event, value) : value);
    return view.free && !view.dirty ? { type: "same" } : render();
  },
  frame(index, { time, dt, width, height, reduced = false }) {
    const draw = view?.canvases[index];
    if (!draw) return { type: "same" };
    const context = new Drawing2D(width, height);
    draw(context, { time, dt, width, height, reduced });
    return { type: "frame", canvas: index, draw: context.out, tree: view.dirty ? render() : null };
  },
  push(slot, value) {
    Object.assign(entry(slot), { value, error: null });
    return render();
  },
  fail(slot, message) {
    entry(slot).error = message;
    return render();
  },
};
