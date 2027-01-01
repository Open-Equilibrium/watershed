const LIST = Symbol("list");
const ORDERS = 32, WATCHED = 500, QUERIES = 256;
const FINDS = { ids: false, picks: [] };
const HANDLES = 0, LAYOUT = 1, LATE = 2;
let view = null;
let owner = null;

class Node {
  constructor(type, parent) {
    Object.assign(this, {
      type, parent, place: 0, props: null, kids: null, seen: 0, turn: 0, order: -1, cells: null, at: 0,
      ids: null, id: 0, heard: null, ref: null, element: null, box: null, held: null, given: null,
      host: null, form: null, pick: null, options: [], legend: null, out: null, inner: [], own: null, pen: null, entry: null, shown: "", looks: null, styled: null, sides: null,
    });
  }
}

function place(parent, given, type) {
  const kids = parent.kids ??= new Map();
  let name = given;
  let node = kids.get(name);
  if (node !== undefined && node.turn === view.turn) node = kids.get(name = `/${parent.seen}${given}`);
  if (node === undefined || node.type !== type) {
    if (node !== undefined) view.gone.push(node);
    node = new Node(type, parent);
    kids.set(name, node);
  }
  node.turn = view.turn;
  node.seen = 0;
  parent.seen++;
  return node;
}

function sweep(parent) {
  if (parent.kids === null || parent.kids.size === parent.seen) return;
  for (const [name, node] of parent.kids) {
    if (node.turn === view.turn) continue;
    parent.kids.delete(name);
    view.gone.push(node);
  }
}

function listen(node, name) {
  node.ids ??= {};
  if (node.ids[name] === undefined) {
    node.ids[name] = ++view.handlers;
    view.listeners.set(node.ids[name], { node, name });
  }
  return node.ids[name];
}

function follow(node) {
  node.id = ++view.tracked;
  view.follows++;
}

function track(node) {
  view.spared.delete(node);
  if (node.id === 0 && node.order >= 0) {
    follow(node);
    node.out.props.ref = node.id;
    view.stale = view.told = true;
    if (watched() > WATCHED) fit();
  }
  return node;
}

function spare(node) {
  view.spared.delete(node);
  view.follows--;
  node.id = 0;
  delete node.out.props.ref;
  view.stale = view.told = true;
}

function share() {
  if (watched() > WATCHED) fit();
  for (const node of view.eager) {
    if (watched() >= WATCHED) return;
    follow(node);
    view.spared.add(node);
    node.out.props.ref = node.id;
  }
}

function component(child, node, out) {
  const outer = view.effects;
  const own = view.effects = [];
  owner = node;
  node.at = 0;
  node.given = child.props;
  const made = child.type(child.props);
  owner = null;
  const inner = view.effects = [];
  encode([made], node, out);
  view.effects = outer;
  outer.push(...inner, ...own);
}

function hosted(child, node) {
  const { type } = child;
  node.place ||= ++view.nodes;
  if (node.order !== view.order.length) view.moved = true;
  node.order = view.order.length;
  view.order.push(node);
  const props = {};
  for (const name in child.props) {
    const value = child.props[name];
    if (name === "ref") view.refs.push([node, value]);
    else if (typeof value !== "function") props[name] = value;
    else if (name === "draw") props.draw = { canvas: view.canvases.length };
    else props[name] = { handler: listen(node, name) };
  }
  for (const [on, held] of node.heard ?? []) if (held.length > 0) props[on] ??= { handler: listen(node, on) };
  if (type === "canvas") view.canvases.push(node);
  if (child.props.ref || child.props.onScroll) {
    view.spared.delete(node);
    if (node.id === 0) follow(node);
  } else if (node.id === 0 && view.eager.length < WATCHED && (type === "textarea" || awaited(node, child.props))) view.eager.push(node);
  if (node.id !== 0) props.ref = node.id;
  props.key = node.place;
  if (props.autoFocus && node.props === null) view.first = node;
  node.props = child.props;
  if (node.looks) props.style = worn(node);
  for (const side in node.sides) {
    const { value, base } = node.sides[side];
    if (base === node.props[side]) props[side] = value;
    else delete node.sides[side];
  }
  if (node.pen) resized(node);
  dwell(node, view.host);
  if (OWNED.has(type)) begin(node);
  const outer = view.host;
  view.host = node;
  const children = encode(child.children, node, []);
  view.host = outer;
  sweep(node);
  if (type === "details" && !children.some((inner) => inner.type === "summary")) throw new Error("<details> needs a <summary>; it is what the reader sees and opens");
  node.inner = children;
  return node.out = { type, props, children: [...barsOf(node), ...children] };
}

function encode(children, parent, out) {
  for (let index = 0; index < children.length; index++) {
    const child = children[index];
    if (child === null || child === undefined || typeof child === "boolean") continue;
    if (typeof child !== "object" && typeof child !== "function") {
      out.push(child);
      continue;
    }
    const list = Array.isArray(child);
    if (!list && (typeof child === "function" || child.type === undefined)) {
      throw new Error("a function or an object is not something to show; turn it into text or an element");
    }
    const key = list ? undefined : child.props.key;
    const own = key === undefined || key === null ? index : `.${key}`;
    const node = place(parent, own, list ? LIST : child.type);
    if (list) encode(child, node, out);
    else if (child.type === Fragment) encode(child.children, node, out);
    else if (typeof child.type === "function") component(child, node, out);
    else {
      out.push(hosted(child, node));
      continue;
    }
    sweep(node);
  }
  return out;
}

function unmount(node) {
  for (const held of node.cells ?? []) {
    held.gone = true;
    if (held.timer) view.timers.delete(held.timer);
    if (held.slot !== undefined) {
      view.slots.delete(held.slot);
      view.spare.push(held.slot);
    }
    held.clean?.();
    held.clean = null;
  }
  for (const id of Object.values(node.ids ?? {})) view.listeners.delete(id);
  if (node.id !== 0) view.follows--;
  view.spared.delete(node);
  if (node.ref) refer(node, null);
  for (const observer of view.observers) observer.forget(node);
  view.layers = view.layers.filter((layer) => layer !== node);
  if (view.focused === node) view.focused = null;
  node.order = -1;
  node.box = null;
  for (const kid of node.kids?.values() ?? []) unmount(kid);
}

function refer(node, ref) {
  if (node.ref === ref) return;
  const old = node.ref;
  node.ref = ref;
  if (node.unrefer) node.unrefer();
  else if (typeof old === "function") old(null);
  else if (old && old.current === node.element) old.current = null;
  node.unrefer = ref ? lend(ref, handle(node)) : null;
}

function lend(ref, value) {
  if (typeof ref !== "function") ref.current = value;
  const undo = typeof ref === "function" ? ref(value) : null;
  return typeof undo === "function" ? undo : null;
}

function flush(turn, rank = LATE) {
  const ready = (effect) => effect.turn <= turn && effect.held.rank <= rank;
  const due = view.pending.filter((effect) => ready(effect) && !effect.held.gone);
  view.pending = view.pending.filter((effect) => !ready(effect));
  for (const { held } of due) {
    held.clean?.();
    held.clean = null;
  }
  for (const { held, run } of due) {
    const clean = run();
    if (typeof clean === "function") held.clean = clean;
  }
}

function commit() {
  for (const node of view.gone.splice(0)) unmount(node);
  share();
  const last = view.orders.at(-1)?.[1];
  if (view.moved || last?.length !== view.order.length) view.orders = [...view.orders, [view.turn, view.order]].slice(-ORDERS);
  if (view.placed) enact();
  else view.waits = true;
}

const later = (run) => void view.queue.push({ run, pressed: view.pressed });

const orderAt = (turn) => view.orders.findLast(([held]) => held <= turn)?.[1];

function enact() {
  view.waits = false;
  const kept = new Set(view.refs.map(([node]) => node));
  for (const node of view.referred) if (node.ref && !kept.has(node)) refer(node, null);
  view.referred = kept;
  for (const [node, ref] of view.refs) refer(node, ref);
  for (const [held, run, deps] of view.effects) {
    held.deps = deps ?? null;
    view.pending.push({ held, run, turn: view.turn });
  }
  view.pending.sort((one, other) => one.turn - other.turn || one.held.rank - other.held.rank);
  if (view.first) ask(view.first, "focus");
  view.first = null;
  flush(view.turn, view.follows === 0 ? LATE : HANDLES);
}

function render() {
  for (let turn = 0; ; turn++) {
    if (turn > 25) throw new Error("an effect sets state on every render; give useEffect its dependencies");
    Object.assign(view, { dirty: false, host: null, canvases: [], order: [], refs: [], effects: [], eager: [], queries: 0 });
    view.turn++;
    view.top.seen = 0;
    const root = encode([{ type: view.component, props: {}, children: [] }], view.top, []);
    sweep(view.top);
    if (root.length !== 1 || typeof root[0] !== "object") throw new Error("a view renders exactly one root element");
    present();
    commit();
    if (!view.dirty) return root[0];
  }
}

function answered(slot, change) {
  const held = view.slots.get(slot);
  if (!held) return;
  Object.assign(held, change);
  view.dirty = true;
}

globalThis.__liquid_view = {
  mount(component) {
    if (typeof component !== "function") throw new Error("ui.tsx exports its view as the default function");
    view = {
      component, top: new Node(null, null), turn: view?.turn ?? 0, dirty: true, fault: null, moved: true, nodes: view?.nodes ?? 0, handlers: view?.handlers ?? 0, tracked: 0, follows: 0,
      cells: 0, placed: false, waits: false, first: null, look: false, tree: null, themes: [], asks: SAID, gone: [], pending: [], orders: [], spare: [],
      host: null, last: null, stale: false, told: false, restore: new Set(), queue: [], pressed: false, layers: [],
      canvases: [], order: [], refs: [], effects: [], referred: new Set(), listeners: new Map(), slots: new Map(),
      coded: false, reads: [], readings: view?.readings ?? 0, timers: new Map(), frames: new Map(), window: new Map(), muted: false, focused: null, pens: new Set(), observers: new Set(), spared: new Set(), eager: [],
    };
  },
  notify() {
    view.pressed = false;
    const due = view.look;
    if (due) notify();
    return due;
  },
  place() { view.placed = true; },
  settle() {
    if (view.fault && !view.dirty) throw view.fault.error;
    const due = view.placed && view.waits;
    if (!view.dirty && !due) {
      restore();
      const next = view.queue.shift();
      if (next) {
        view.pressed = next.pressed;
        next.run();
        return true;
      }
      if (!view.stale || !present() && !view.told) return false;
      view.tree = view.last;
      view.told = false;
      return true;
    }
    owner = null;
    try {
      if (view.dirty) {
        view.tree = view.last = render();
        view.restore.clear();
        view.told = false;
        view.fault = null;
      } else enact();
    } catch (error) {
      view.fault = { error };
      throw error;
    }
    return true;
  },
  broken: () => view.fault !== null,
  animate,
  seen,
  take() {
    drawings();
    swept();
    const { tree, moved, turn, pending, timers } = view;
    if (tree !== null) Object.assign(view, { tree: null, moved: false });
    return {
      tree, moved: tree !== null && moved, turn, wait: pending.length > 0, asks: view.asks.splice(0), animate: view.frames.size > 0, read: wantedRead(), window: [...view.window].filter(([, held]) => held.length > 0).map(([on]) => on),
      timers: [...timers].map(([id, { ms, again }]) => again ? [id, ms] : [id, ms, 1]),
      ...skips.length > 0 ? { notes: skips.splice(0) } : {},
    };
  },
  dispatch(id, value) {
    const held = view.listeners.get(id);
    if (!held) return fire(id);
    const on = held.name === "onChange" ? "onInput" : held.name;
    const path = climb(on, held.node).map(([node]) => [node.ids[on]]);
    return happen({ on, path, value: value !== null && typeof value === "object" ? value : { value } }, held.node);
  },
  step(step, turn) {
    view.pressed = true;
    const order = orderAt(turn);
    const target = order?.[step.target];
    return happen(step, target?.order >= 0 ? target : null);
  },
  find(turn, targets) {
    const order = orderAt(turn) ?? [];
    return targets.map((target) => order[target]?.order ?? -1);
  },
  measured(turn, boxes) {
    laid(boxes);
    flush(turn);
  },
  received,
  audit: (written) => written.map(audit),
  themed([maps, places]) {
    view.themes = places.map((place) => maps[place]);
  },
  frame(index, info) {
    const node = view.canvases[index];
    if (!node) return null;
    const context = new Drawing2D(info.width, info.height);
    const held = view.themes[index] ?? {};
    const style = { getPropertyValue: (name) => held[name] ?? "" };
    painting = context;
    try { node.props.draw(context, { ...info, style }); } finally { painting = null; }
    return context.out;
  },
  push: (slot, value) => answered(slot, { value, error: null }),
  fail: (slot, error) => answered(slot, { error }),
};
