const SINGLE = words("onPointerEnter onPointerLeave onMouseEnter onMouseLeave onScroll onInvalid onToggle onBeforeToggle onClose onCancel");

class AppEvent {
  #fixed; #stopped = false;
  constructor(on, value, target) {
    const { fixed = false, ...given } = value;
    this.#fixed = fixed;
    const type = on === "onDoubleClick" ? "dblclick" : on.slice(2).toLowerCase();
    Object.assign(this, given, { type, target, currentTarget: target, defaultPrevented: false });
  }
  static stopped(event) { return event.#stopped; }
  get nativeEvent() { return this; }
  preventDefault() {
    if (this.#fixed) throw new Error("in a text field preventDefault() stops Enter, Tab, Escape and the up and down arrows; to refuse typed text, leave it out in onChange");
    this.defaultPrevented = true;
  }
  isDefaultPrevented() { return this.defaultPrevented; }
  stopPropagation() { this.#stopped = true; }
  isPropagationStopped() { return this.#stopped; }
  persist() {}
}

function climb(on, node) {
  const path = [];
  for (let up = node; up; up = SINGLE.has(on) ? null : up.host) if (typeof up.props?.[on] === "function") path.push([up]);
  return path;
}

function emit(on, node, value = {}, path = climb(on, node)) {
  const event = new AppEvent(on, value, handle(node));
  aired(on, event, true);
  if (AppEvent.stopped(event)) return event;
  for (const [held, x, y, width, height] of path) {
    if (typeof x === "number") Object.assign(event, { x, y, width, height });
    event.currentTarget = handle(held);
    held.props[on]?.(event);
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
    const value = stepped(numeric(node), valueOf(node), count);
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

function happen({ on, path, value, boxes }, target) {
  if (boxes) laid(boxes);
  if (on === "onFiles") return picked(value) === true;
  const heard = path.map(([id, ...at]) => [view.listeners.get(id)?.node, ...at]).filter(([node]) => node);
  const source = target ?? heard[0]?.[0];
  if (!source) return false;
  if (typeof value.from === "number" && source.own) Object.assign(source.own, { from: value.from, to: value.to });
  if (typeof value.clientX === "number") Object.assign(value, { clientX: value.clientX - page.x, clientY: value.clientY - page.y });
  if (on in MOUSE) return pointed(on, source, value, heard);
  const act = DEFAULTS[on];
  return act ? act(source, value, heard) === true : emit(on, source, value, heard).defaultPrevented;
}
