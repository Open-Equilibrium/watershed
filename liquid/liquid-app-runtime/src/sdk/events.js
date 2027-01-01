const SINGLE = words("onPointerEnter onPointerLeave onMouseEnter onMouseLeave onScroll onInvalid onToggle onBeforeToggle onClose onCancel");
const ALONE = new Set([...SINGLE, "onFocus", "onBlur"]);
const TYPES = new Map([...EVENTS].map((on) => [on === "onDoubleClick" ? "dblclick" : on.slice(2).toLowerCase(), on]));

class AppEvent {
  #fixed; #stopped = false; #halted = false; #passive = false;
  constructor(on, value, target) {
    const { fixed = false, ...given } = value;
    this.#fixed = fixed;
    const type = on === "onDoubleClick" ? "dblclick" : on.slice(2).toLowerCase();
    Object.assign(this, given, { type, target, currentTarget: target, defaultPrevented: false });
  }
  static stopped(event) { return event.#stopped; }
  static halted(event) { return event.#halted; }
  static hand(event, { run, passive }) {
    event.#passive = passive;
    try { run(event); } finally { event.#passive = false; }
  }
  get nativeEvent() { return this; }
  preventDefault() {
    if (this.#passive) return;
    if (this.#fixed) throw new Error("in a text field preventDefault() stops Enter, Tab, Escape and the up and down arrows; to refuse typed text, leave it out in onChange");
    this.defaultPrevented = true;
  }
  isDefaultPrevented() { return this.defaultPrevented; }
  stopPropagation() { this.#stopped = true; }
  stopImmediatePropagation() { this.#stopped = this.#halted = true; }
  isPropagationStopped() { return this.#stopped; }
  persist() {}
}

function climb(on, node) {
  const path = [];
  for (let up = node; up; up = SINGLE.has(on) ? null : up.host) if (typeof up.props?.[on] === "function" || hearsOn(up, on)) path.push([up]);
  return path;
}

const hearsOn = (node, on) => (node.heard?.get(on) ?? []).length > 0;

function at(event, [held, x, y, width, height]) {
  if (typeof x === "number") Object.assign(event, { x, y, width, height });
  event.currentTarget = handle(held);
  return held;
}

function listened(on, node, event, path) {
  const steps = path.filter(([held]) => hearsOn(held, on) && (held === node || !ALONE.has(on)));
  for (const capture of [true, false]) {
    for (const step of capture ? [...steps].reverse() : steps) {
      ring(at(event, step).heard, on, event, capture);
      if (AppEvent.stopped(event)) return;
    }
  }
}

function emit(on, node, value = {}, path = climb(on, node)) {
  const event = new AppEvent(on, value, handle(node));
  aired(on, event, true);
  if (!AppEvent.stopped(event)) listened(on, node, event, path);
  if (AppEvent.stopped(event)) return event;
  for (const step of path) {
    at(event, step).props[on]?.(event);
    if (AppEvent.stopped(event)) return event;
  }
  aired(on, event);
  return event;
}

const MOUSE = { onPointerDown: "onMouseDown", onPointerMove: "onMouseMove", onPointerUp: "onMouseUp", onPointerEnter: "onMouseEnter", onPointerLeave: "onMouseLeave" };

function pointed(on, node, value, path) {
  const stopped = emit(on, node, value, path).defaultPrevented;
  if (on === "onPointerDown") view.muted = stopped;
  const muted = view.muted && !SINGLE.has(on);
  if (on === "onPointerUp" || on === "onPointerCancel") view.muted = false;
  return !muted && emit(MOUSE[on], node, value, path).defaultPrevented;
}

const DEFAULTS = {
  onClick: (node, value, path) => press(node, value, path),
  onEnter: (node) => void enter(node),
  onInput(node, value, path) {
    if (isOff(node)) return;
    if (node.own) write(node, value);
    emit("onInput", node, value, path);
    emit("onChange", node, value);
  },
  onStep(node, { count }) {
    if (node.props.readOnly) return;
    const value = stepped(numeric(node), valueOf(node), count, 1);
    if (value !== valueOf(node)) DEFAULTS.onInput(node, { value });
  },
  onBlur(node, value, path) {
    if (node.own?.dirty && !node.own.touched) {
      node.own.touched = true;
      view.stale = true;
    }
    emit("onBlur", node, value, path);
  },
  onEscape: (node) => void dismiss(node),
};

const ACTS = words("onFocus onClick onDoubleClick onKeyDown onKeyUp onInput onStep onEnter");

function focusedBy(on, node) {
  if (on === "onBlur" && view.focused === node) view.focused = null;
  if (!ACTS.has(on)) return;
  for (let up = node; up; up = up.host) if (takesFocus(up)) return void (view.focused = up);
}

const pasted = ({ text, ...value }) => ({
  ...value,
  clipboardData: { types: ["text/plain"], items: [], files: [], getData: (kind) => /^text(\/plain)?$/i.test(kind) ? text : "" },
});

function happen({ on, path, value, boxes }, target) {
  if (boxes) laid(boxes);
  if (on === "onFiles") return picked(value) === true;
  const heard = path.map(([id, ...at]) => [view.listeners.get(id)?.node, ...at]).filter(([node]) => node);
  const source = target ?? heard[0]?.[0];
  if (!source) return false;
  if (typeof value.from === "number" && source.own) Object.assign(source.own, { from: value.from, to: value.to });
  if (typeof value.clientX === "number") Object.assign(value, { clientX: value.clientX - page.x, clientY: value.clientY - page.y });
  if (on === "onPaste") return emit(on, source, pasted(value), heard).defaultPrevented;
  if (on in MOUSE) return pointed(on, source, value, heard);
  focusedBy(on, source);
  const act = DEFAULTS[on];
  return act ? act(source, value, heard) === true : emit(on, source, value, heard).defaultPrevented;
}
