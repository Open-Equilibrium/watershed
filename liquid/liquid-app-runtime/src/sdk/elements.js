const NONE = new Array(24).fill(0);
const SIZES = ["offsetLeft", "offsetTop", "offsetWidth", "offsetHeight", "clientLeft", "clientTop", "clientWidth", "clientHeight"];
const [SCROLL_X, SCROLL_Y, SCROLL_WIDTH, SCROLL_HEIGHT, CONTENT, SEEN] = [12, 13, 14, 15, 16, 20];
const SMOOTH = { smooth: true, auto: false, instant: false };

const handle = (node) => node.element ??= new AppElement(node);
const nodeOf = (element) => {
  const node = element instanceof AppElement ? AppElement.node(element) : null;
  if (!node) throw new Error("this takes an element, for example ref.current or event.currentTarget");
  return node;
};
const boxOf = (node) => track(node).box ?? NONE;
const rect = ([x, y, width, height]) => ({ x, y, width, height, left: x, top: y, right: x + width, bottom: y + height });

function ask(node, what, ...given) {
  if (node.order >= 0) view.asks.push([track(node).id, what, ...given]);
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

function laid(boxes) {
  const known = new Map(boxes.map(([id, ...box]) => [id, box.length > 0 ? box : null]));
  if (known.size === 0) return;
  for (const node of view.order) if (known.has(node.id)) node.box = known.get(node.id);
  view.look = view.observers.size > 0;
}

function notify() {
  view.look = false;
  for (const observer of [...view.observers]) observer.look();
}

class AppElement {
  #node;
  constructor(node) { this.#node = node; }
  static node(element) { return element.#node; }
  get tagName() { return this.#node.type.toUpperCase(); }
  get id() { return `${this.#node.props.id ?? ""}`; }
  get className() { return `${this.#node.props.className ?? ""}`; }
  get name() { return `${this.#node.props.name ?? ""}`; }
  get type() { return `${this.#node.props.type ?? ""}`; }
  get disabled() { return this.#node.props.disabled === true; }
  get dataset() {
    const given = Object.entries(this.#node.props).filter(([name]) => name.startsWith("data-"));
    return Object.fromEntries(given.map(([name, value]) => [name.slice(5).replace(/-./g, (part) => part[1].toUpperCase()), `${value}`]));
  }
  get value() {
    const { typed, props } = this.#node;
    return typed?.value ?? props.value ?? props.defaultValue ?? "";
  }
  set value(_) { throw new Error("set the value with the prop value and useState"); }
  get checked() { return this.#node.typed?.checked ?? this.#node.props.checked === true; }
  set checked(_) { throw new Error("set checked with the prop checked and useState"); }
  get parentElement() {
    let up = this.#node.parent;
    while (up && typeof up.type !== "string") up = up.parent;
    return up ? handle(up) : null;
  }
  getAttribute(name) {
    const value = this.#node.props[{ class: "className", for: "htmlFor", tabindex: "tabIndex" }[name] ?? name];
    return value === undefined || value === null || typeof value === "function" ? null : `${value}`;
  }
  contains(other) {
    for (let up = other ? nodeOf(other) : null; up; up = up.parent) if (up === this.#node) return true;
    return false;
  }
  getBoundingClientRect() { return rect(boxOf(this.#node)); }
  get scrollLeft() { return boxOf(this.#node)[SCROLL_X]; }
  set scrollLeft(left) { scroll(this.#node, left, null, false); }
  get scrollTop() { return boxOf(this.#node)[SCROLL_Y]; }
  set scrollTop(top) { scroll(this.#node, null, top, false); }
  get scrollWidth() { return boxOf(this.#node)[SCROLL_WIDTH]; }
  get scrollHeight() { return boxOf(this.#node)[SCROLL_HEIGHT]; }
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
  focus() { ask(this.#node, "focus"); }
  blur() { ask(this.#node, "blur"); }
  setPointerCapture() { ask(this.#node, "capture"); }
  releasePointerCapture() { ask(this.#node, "release"); }
}
SIZES.forEach((name, at) => Object.defineProperty(AppElement.prototype, name, {
  get() { return Math.round(boxOf(AppElement.node(this))[at + 4]); },
}));
const ABSENT = {
  style: "use the prop style", classList: "use className", innerHTML: "write the elements as TSX", textContent: "keep the text in state",
  innerText: "keep the text in state", closest: "use event.currentTarget, or data- attributes", matches: "compare id, className or dataset",
  querySelector: "give the element its own ref", querySelectorAll: "give each element its own ref", children: "give each element its own ref",
  addEventListener: "use a prop such as onKeyDown", appendChild: "render the element", animate: "use @keyframes or transition",
  click: "call the function that onClick calls", select: "use focus()", getContext: "use <canvas draw>", showModal: "use a <div> with position: absolute",
};
for (const [name, hint] of Object.entries(ABSENT)) {
  const missing = () => { throw new Error(`an App element has no ${name}; ${hint}`); };
  Object.defineProperty(AppElement.prototype, name, { get: missing, set: missing });
}

class AppEvent {
  #fixed; #stopped = false;
  constructor(on, value, target) {
    const { fixed = false, ...given } = value;
    this.#fixed = fixed;
    const type = on === "onDoubleClick" ? "dblclick" : on.slice(2).toLowerCase();
    Object.assign(this, given, { type, target, currentTarget: target, defaultPrevented: false });
  }
  static stopped(event) { return event.#stopped; }
  preventDefault() {
    if (this.#fixed) throw new Error("in a text field preventDefault() stops Enter, Tab, Escape and the up and down arrows; to refuse typed text, leave it out in onChange");
    this.defaultPrevented = true;
  }
  stopPropagation() { this.#stopped = true; }
}

function happen({ on, path, value, boxes }, target) {
  if (boxes) laid(boxes);
  const source = target ?? path.map(([id]) => view.listeners.get(id)?.node).find(Boolean);
  if (!source) return false;
  if (value.value !== undefined || value.checked !== undefined) source.typed = value;
  const event = new AppEvent(on, value, handle(source));
  for (const [id, x, y, width, height] of path) {
    const held = view.listeners.get(id);
    if (!held) continue;
    if (typeof x === "number") Object.assign(event, { x, y, width, height });
    event.currentTarget = handle(held.node);
    held.node.props[held.name](event);
    if (AppEvent.stopped(event)) break;
  }
  return event.defaultPrevented;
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

globalThis.IntersectionObserver = class IntersectionObserver extends Observer {
  #steps;
  constructor(run, { root = null, rootMargin = "0px", threshold = 0 } = {}) {
    super(run);
    if (root !== null || !/^(0(px|%)?\s*)+$/.test(rootMargin)) {
      throw new Error("IntersectionObserver takes only threshold; what counts is the part people can see, in scroll areas too");
    }
    this.#steps = [threshold].flat();
  }
  changed(box) {
    const seen = box.slice(SEEN);
    const isIntersecting = seen[2] >= 0;
    const area = box[2] * box[3];
    const ratio = !isIntersecting ? 0 : area > 0 ? Math.min(1, seen[2] * seen[3] / area) : 1;
    const passed = this.#steps.filter((step) => ratio >= step).length;
    const intersectionRect = rect(isIntersecting ? seen : NONE);
    return { state: `${isIntersecting} ${isIntersecting ? passed : 0}`, entry: { isIntersecting, intersectionRatio: ratio, boundingClientRect: rect(box), intersectionRect } };
  }
};
