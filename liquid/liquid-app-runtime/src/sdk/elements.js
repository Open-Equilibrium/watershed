const NONE = new Array(24).fill(0);
const SIZES = ["offsetLeft", "offsetTop", "offsetWidth", "offsetHeight", "clientLeft", "clientTop", "clientWidth", "clientHeight"];
const INNER = 8;
const [SCROLL_X, SCROLL_Y, SCROLL_WIDTH, SCROLL_HEIGHT, CONTENT, SEEN, TEXT_HIGH, ROWS_HIGH] = [12, 13, 14, 15, 16, 20, 24, 25];
const PICKED = new Set(["checkbox", "radio", "select-one", "select-multiple", "file"]);
const SMOOTH = { smooth: true, auto: null, instant: false };

const handle = (node) => node.element ??= new AppElement(node);
const nodeOf = (element) => {
  const node = element instanceof AppElement ? AppElement.node(element) : null;
  if (!node) throw new Error("this takes an element, for example ref.current or event.currentTarget");
  return node;
};
const boxOf = (node) => track(node).box ?? NONE;
const rect = ([x, y, width, height]) => ({ x, y, width, height, left: x, top: y, right: x + width, bottom: y + height });
const onPage = ([x, y, ...size]) => rect([x - page.x, y - page.y, ...size]);

function ask(node, what, ...given) {
  if (node.order < 0) return;
  view.asks.push([track(node).id, what, ...given]);
  if (what === "focus") view.focused = node;
}

function smoothly(behavior = "auto") {
  if (!(behavior in SMOOTH)) throw new Error(`behavior is "smooth" or "instant", not "${behavior}"`);
  return SMOOTH[behavior];
}

function scroll(node, left, top, smooth) {
  const box = boxOf(node);
  const within = (value, at) => value === null ? null : Math.min(Math.max(Number(value) || 0, 0), Math.max(0, box[at + 2] - box[at - 2]));
  const [x, y] = [within(left, SCROLL_X), within(top, SCROLL_Y)];
  if (!smooth && node.box) {
    node.box[SCROLL_X] = x ?? box[SCROLL_X];
    node.box[SCROLL_Y] = y ?? box[SCROLL_Y];
  }
  ask(node, "scroll", x, y, smooth);
}

const heightOf = (node) => wornAt(node, "height");

function tallOf(node) {
  const box = boxOf(node);
  const height = heightOf(node);
  if (box[TEXT_HIGH] === undefined || height === node.tall) return box[SCROLL_HEIGHT];
  return Math.max(box[TEXT_HIGH], height === "" || height === "auto" ? box[ROWS_HIGH] : Number.parseFloat(height) || 0);
}

function laid(boxes) {
  const known = new Map(boxes.map(([id, ...box]) => [id, box.length > 0 ? box : null]));
  if (known.size === 0) return;
  for (const node of view.order) if (known.has(node.id)) {
    node.box = known.get(node.id);
    if (node.type === "textarea") node.tall = heightOf(node);
  }
  view.look = view.observers.size > 0;
  const [x, y, wide, tall] = known.get(0) ?? [page.x, page.y, page.wide, page.tall];
  Object.assign(page, { wide, tall });
  seen({ x, y });
}

function notify() {
  view.look = false;
  for (const observer of [...view.observers]) observer.look();
}

function sized(node, side, size) {
  if (node.type !== "canvas") throw new Error("write width and height on the element; only a <canvas> takes them from code");
  const value = Math.trunc(Number(size)) || 0;
  if (node.id < 0) node.props[side] = value;
  else if (sideOf(node, side) !== value) {
    (node.sides ??= {})[side] = { value, base: node.props[side] };
    if (node.out) node.out.props[side] = value;
    view.stale = view.told = true;
  }
  const [width, height] = sizeOf(node);
  if (node.pen) {
    Object.assign(node.pen, { width, height });
    node.pen.reset();
  }
  if (node.entry) weigh(node);
}

class AppElement {
  #node;
  constructor(node) { this.#node = node; }
  static node(element) { return element.#node; }
  get tagName() { return this.#node.type.toUpperCase(); }
  get id() { return `${this.#node.props.id ?? ""}`; }
  get className() { return `${this.#node.props.className ?? ""}`; }
  get name() { return `${this.#node.props.name ?? ""}`; }
  get type() {
    const { type, props } = this.#node;
    return type === "input" ? kindOf(this.#node) : type === "select" ? `select-${props.multiple ? "multiple" : "one"}` : type === "textarea" ? type : `${props.type ?? (type === "button" ? "submit" : "")}`;
  }
  get disabled() { return isOff(this.#node); }
  get dataset() {
    const given = Object.entries(this.#node.props).filter(([name]) => name.startsWith("data-"));
    return Object.fromEntries(given.map(([name, value]) => [name.slice(5).replace(/-./g, (part) => part[1].toUpperCase()), `${value}`]));
  }
  get style() { return styleOf(this.#node); }
  set style(_) { throw new Error("set each property, for example element.style.color, or use the prop style"); }
  get parentElement() { return this.#node.host ? handle(this.#node.host) : null; }
  getAttribute(name) {
    const value = this.#node.props[ALIAS[name] ?? name];
    return value === undefined || value === null || typeof value === "function" ? null : `${value}`;
  }
  matches(selector) { return meets(this.#node, selectorOf(`${selector}`), this.#node); }
  closest(selector) {
    const all = sought(selector);
    for (let up = this.#node; up; up = up.host) if (meets(up, all, this.#node)) return handle(up);
    return null;
  }
  querySelector(selector) { return this.querySelectorAll(selector)[0] ?? null; }
  querySelectorAll(selector) { return found(selector, this.#node).map(handle); }
  contains(other) {
    return other ? inside(nodeOf(other), this.#node) : false;
  }
  getBoundingClientRect() { return onPage(boxOf(this.#node)); }
  get scrollLeft() { return boxOf(this.#node)[SCROLL_X]; }
  set scrollLeft(left) { scroll(this.#node, left, null, false); }
  get scrollTop() { return boxOf(this.#node)[SCROLL_Y]; }
  set scrollTop(top) { scroll(this.#node, null, top, false); }
  get scrollWidth() { return Math.round(boxOf(this.#node)[SCROLL_WIDTH]); }
  get scrollHeight() { return Math.round(tallOf(this.#node)); }
  scrollTo(to, top) {
    if (typeof to === "object" && to !== null) scroll(this.#node, to.left ?? null, to.top ?? null, smoothly(to.behavior));
    else scroll(this.#node, to, top ?? null, false);
  }
  scrollBy(by, top) {
    const { left = 0, top: down = 0, behavior } = typeof by === "object" && by !== null ? by : { left: by, top };
    scroll(this.#node, this.scrollLeft + left, this.scrollTop + down, smoothly(behavior));
  }
  scrollIntoView(how) {
    const { block = "start", inline = "nearest", behavior } = typeof how === "object" && how !== null ? how : { block: how === false ? "end" : "start" };
    for (const place of [block, inline]) {
      if (!["start", "center", "end", "nearest"].includes(place)) throw new Error(`scrollIntoView takes start, center, end or nearest, not ${place}`);
    }
    ask(this.#node, "reveal", block, inline, smoothly(behavior));
  }
  get width() { return this.#node.type === "canvas" ? sizeOf(this.#node)[0] : this.offsetWidth; }
  get height() { return this.#node.type === "canvas" ? sizeOf(this.#node)[1] : this.offsetHeight; }
  set width(size) { sized(this.#node, "width", size); }
  set height(size) { sized(this.#node, "height", size); }
  getContext(kind) { return penOf(this.#node, kind); }
  click() {
    const outer = view.coded;
    view.coded = true;
    try { press(this.#node, {}); } finally { view.coded = outer; }
  }
  addEventListener(type, run, options) {
    const [node, on] = [this.#node, TYPES.get(type)];
    if (!on || on === "onChange" && !PICKED.has(this.type)) throw new Error(`an App element hears ${[...TYPES.keys()].join(", ")}, not ${type}${on ? " here; use input" : ""}`);
    hear(node.heard ??= new Map(), on, run, options);
    if (!node.out || Object.hasOwn(node.out.props, on)) return;
    node.out.props[on] = { handler: listen(node, on) };
    view.stale = view.told = true;
  }
  removeEventListener(type, run, options) {
    const [store, on] = [this.#node.heard, TYPES.get(type)];
    const held = heldAs(store?.get(on), run, options);
    if (held) unheard(store, on, held);
  }
  focus() { ask(this.#node, "focus"); }
  blur() { ask(this.#node, "blur"); }
  setPointerCapture() { ask(this.#node, "capture"); }
  releasePointerCapture() { ask(this.#node, "release"); }
}
SIZES.forEach((name, at) => Object.defineProperty(AppElement.prototype, name, {
  get() { return Math.round(boxOf(AppElement.node(this))[at + 4]); },
}));
const ABSENT = {
  classList: "use className", innerHTML: "write the elements as TSX",
  children: "give each element its own ref",
  appendChild: "render the element", animate: "use @keyframes or transition",
  submit: "use requestSubmit()",
  toDataURL: "Apps cannot read pixels", toBlob: "Apps cannot read pixels",
};
for (const [name, hint] of Object.entries(ABSENT)) {
  const missing = () => { throw new Error(`an App element has no ${name}; ${hint}`); };
  Object.defineProperty(AppElement.prototype, name, { get: missing, set: missing });
}

for (const name of ["textContent", "innerText"]) {
  const refuse = () => { throw new Error(`an App element has no ${name}, except one with contentEditable; keep the text in state`); };
  Object.defineProperty(AppElement.prototype, name, {
    get() {
      const field = view.order.find((node) => node.type === "textarea" && node.host === AppElement.node(this) && writes(node.host));
      return field ? valueOf(field) : refuse();
    },
    set: refuse,
  });
}

class Observer {
  #run; #seen = new Map();
  constructor(run) {
    callable(this.constructor.name, run);
    this.#run = run;
  }
  observe(element) {
    if (!this.#seen.has(nodeOf(element))) this.#seen.set(track(nodeOf(element)), null);
    view.observers.add(this);
    view.look = true;
  }
  unobserve(element) { this.forget(nodeOf(element)); }
  disconnect() {
    this.#seen.clear();
    view.observers.delete(this);
  }
  takeRecords() { return []; }
  forget(node) {
    if (this.#seen.delete(node) && this.#seen.size === 0) view.observers.delete(this);
  }
  look() {
    const entries = [];
    for (const [node, before] of this.#seen) {
      if (!node.box) continue;
      const { state, entry } = this.changed(node.box);
      if (state === before) continue;
      this.#seen.set(node, state);
      entries.push({ target: handle(node), ...entry });
    }
    if (entries.length > 0) this.#run(entries, this);
  }
}

globalThis.ResizeObserver = class ResizeObserver extends Observer {
  changed(box) {
    const [x, y, width, height] = box.slice(CONTENT, SEEN);
    const size = (inlineSize, blockSize) => [{ inlineSize, blockSize }];
    const entry = { contentRect: rect([x, y, width, height]), contentBoxSize: size(width, height), borderBoxSize: size(box[6], box[7]) };
    return { state: `${width} ${height}`, entry };
  }
};

function margins(given) {
  const sides = `${given}`.trim().split(/\s+/).map((side) => /^(-?[\d.]+)(px|%)$|^0$/.exec(side));
  if (sides.length > 4 || sides.includes(null)) throw new Error(`rootMargin takes one to four sizes in px or %, not "${given}"`);
  const [top, right = top, bottom = top, left = right] = sides.map(([, size = 0, unit]) => (whole) => size * (unit === "%" ? whole / 100 : 1));
  return { top, right, bottom, left, none: sides.every(([, size = 0]) => Number(size) === 0) };
}

const near = (side, whole) => Math.abs(side - whole) < 1 / 64 ? whole : side;

function shared([x, y, width, height], [left, top, wide, tall]) {
  const [fromX, fromY] = [Math.max(x, left), Math.max(y, top)];
  const size = [Math.min(x + width, left + wide) - fromX, Math.min(y + height, top + tall) - fromY].map((side) => near(side, 0));
  return size.some((side) => side < 0) ? [0, 0, -1, -1] : [fromX, fromY, ...size];
}

globalThis.IntersectionObserver = class IntersectionObserver extends Observer {
  #steps; #root; #margin;
  constructor(run, { root = null, rootMargin = "0px", threshold = 0 } = {}) {
    super(run);
    this.#root = root === null ? null : track(nodeOf(root));
    this.#margin = margins(rootMargin);
    this.#steps = [threshold].flat();
  }
  #around() {
    if (this.#root === null) return [page.x, page.y, measuredPage().width, page.height];
    const box = boxOf(this.#root);
    return [box[0] + box[INNER], box[1] + box[INNER + 1], box[INNER + 2], box[INNER + 3]];
  }
  #seen(box) {
    if (this.#root === null && this.#margin.none) return box.slice(SEEN);
    const [x, y, width, height] = this.#around();
    const { top, right, bottom, left } = this.#margin;
    return shared(box, [x - left(width), y - top(height), width + left(width) + right(width), height + top(height) + bottom(height)]);
  }
  changed(box) {
    const [x, y, wide, tall] = this.#seen(box);
    const seen = [x, y, near(wide, box[2]), near(tall, box[3])];
    const touches = seen[2] >= 0;
    const area = box[2] * box[3];
    const ratio = !touches ? 0 : area > 0 ? Math.min(1, seen[2] * seen[3] / area) : 1;
    const passed = touches ? this.#steps.filter((step) => ratio >= step).length : 0;
    const isIntersecting = passed > 0;
    const intersectionRect = onPage(touches ? seen : NONE);
    return { state: passed, entry: { isIntersecting, intersectionRatio: ratio, boundingClientRect: onPage(box), intersectionRect } };
  }
};
