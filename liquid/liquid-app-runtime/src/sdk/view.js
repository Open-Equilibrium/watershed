const LIST = Symbol("list");
const ORDERS = 8, WATCHED = 500;
let view = null;
let owner = null;

class Node {
  constructor(type, parent) {
    Object.assign(this, {
      type, parent, props: null, kids: null, seen: 0, turn: 0, order: -1, cells: null, at: 0,
      ids: null, id: 0, key: "", ref: null, element: null, box: null, typed: null, held: null,
    });
  }
}

function place(parent, given, type) {
  const kids = parent.kids ??= new Map();
  let name = given;
  let node = kids.get(name);
  if (node !== undefined && node.turn === view.turn) node = kids.get(name = `${given}/${parent.seen}`);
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
  if (view.follows >= WATCHED) throw new Error(`an App uses at most ${WATCHED} elements through ref; put the ref on the element around them`);
  node.id = ++view.tracked;
  view.follows++;
}

function track(node) {
  if (node.id === 0 && node.order >= 0) {
    follow(node);
    view.dirty = true;
  }
  return node;
}

function component(child, node, out) {
  const outer = view.effects;
  const own = view.effects = [];
  owner = node;
  node.at = 0;
  const made = child.type({ ...child.props, children: child.children });
  owner = null;
  const inner = view.effects = [];
  encode([made], node, out);
  view.effects = outer;
  outer.push(...inner, ...own);
}

function hosted(child, node, key) {
  const { type } = child;
  const free = !KIT.has(type);
  if (node.order !== view.order.length) view.moved = true;
  node.order = view.order.length;
  view.order.push(node);
  const props = {};
  for (const name in child.props) {
    const value = child.props[name];
    if (name === "ref") view.refs.push([node, value]);
    else if (typeof value !== "function") props[name] = value;
    else if (name === "draw") props.draw = { canvas: view.canvases.push(node) - 1 };
    else props[name] = { handler: listen(node, name) };
  }
  if (free && child.props.ref && node.id === 0) follow(node);
  if (node.id !== 0) props.ref = node.id;
  if (key) props.key = key;
  if (props.autoFocus && node.props === null) view.first = node;
  if (child.props.value !== undefined || child.props.checked !== undefined) node.typed = null;
  node.props = child.props;
  const children = encode(child.children, node, []);
  sweep(node);
  return { type, props, children };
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
    const within = typeof parent.type === "string" ? "" : parent.key;
    const named = own !== index || within !== "" ? `${within}/${own}` : "";
    if (list || typeof child.type !== "string") node.key = named;
    if (list) encode(child, node, out);
    else if (child.type === Fragment) encode(child.children, node, out);
    else if (typeof child.type === "function") component(child, node, out);
    else {
      out.push(hosted(child, node, named));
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
  if (node.ref) refer(node, null);
  for (const observer of view.observers) observer.forget(node);
  node.order = -1;
  node.box = null;
  for (const kid of node.kids?.values() ?? []) unmount(kid);
}

function refer(node, ref) {
  if (node.ref === ref) return;
  const old = node.ref;
  node.ref = ref;
  if (typeof old === "function") old(null);
  else if (old && old.current === node.element) old.current = null;
  if (typeof ref === "function") ref(handle(node));
  else if (ref) ref.current = handle(node);
}

function flush(turn) {
  const due = view.pending.filter((effect) => effect.turn <= turn && !effect.held.gone);
  view.pending = view.pending.filter((effect) => effect.turn > turn);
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
  const kept = new Set(view.refs.map(([node]) => node));
  for (const node of view.referred) if (node.ref && !kept.has(node)) refer(node, null);
  view.referred = kept;
  for (const [node, ref] of view.refs) refer(node, ref);
  for (const [held, run, deps] of view.effects) {
    held.deps = deps ?? null;
    view.pending.push({ held, run, turn: view.turn });
  }
  if (view.first) ask(track(view.first), "focus");
  view.first = null;
  view.orders = [...view.orders, [view.turn, view.order]].slice(-ORDERS);
  if (view.follows === 0) flush(view.turn);
}

function render() {
  for (let turn = 0; ; turn++) {
    if (turn > 25) throw new Error("an effect sets state on every render; give useEffect its dependencies");
    Object.assign(view, { dirty: false, canvases: [], order: [], refs: [], effects: [] });
    view.turn++;
    view.top.seen = 0;
    const root = encode([{ type: view.component, props: {}, children: [] }], view.top, []);
    sweep(view.top);
    if (root.length !== 1 || typeof root[0] !== "object") throw new Error("a view renders exactly one root element");
    commit();
    if (!view.dirty) return root[0];
  }
}

function cell(make) {
  if (owner === null) throw new Error("hooks run only while an App view renders");
  owner.cells ??= [];
  const at = owner.at++;
  if (at === owner.cells.length) owner.cells.push(make(view.cells++));
  return owner.cells[at];
}

const same = (a, b) => Array.isArray(a) && Array.isArray(b) && a.length === b.length && a.every((value, at) => Object.is(value, b[at]));

export function useState(initial) {
  const held = cell(() => {
    const made = { value: typeof initial === "function" ? initial() : initial };
    made.set = (next) => {
      const value = typeof next === "function" ? next(made.value) : next;
      if (Object.is(value, made.value)) return;
      made.value = value;
      view.dirty = true;
    };
    return made;
  });
  return [held.value, held.set];
}

export const useRef = (initial) => cell(() => ({ current: initial }));

export function useMemo(make, deps) {
  const held = cell(() => ({ deps: null, value: null }));
  if (!same(held.deps, deps)) Object.assign(held, { value: make(), deps });
  return held.value;
}

export function useEffect(run, deps) {
  const held = cell(() => ({ deps: null, clean: null }));
  if (!same(held.deps, deps)) view.effects.push([held, run, deps]);
}

export function useInterval(run, ms) {
  const held = cell(() => ({ timer: 0, ms: 0, run: null }));
  const paused = run === null || run === false || ms === null;
  if (!paused && (typeof run !== "function" || typeof ms !== "number" || !(ms >= LEAST))) {
    throw new Error("useInterval takes 50 milliseconds or more, or null to stop; for motion use @keyframes or <canvas draw>");
  }
  held.run = run;
  if (held.timer && (paused || held.ms !== ms)) {
    view.timers.delete(held.timer);
    held.timer = 0;
  }
  if (!paused && !held.timer) held.timer = start(() => held.run(), held.ms = ms, true);
}

export function useQuery(name, args) {
  const held = cell((slot) => {
    const made = { slot: view.spare.pop() ?? slot, key: null, value: undefined, error: null };
    view.slots.set(made.slot, made);
    return made;
  });
  const key = JSON.stringify([name, args ?? null]);
  if (held.key !== key) {
    const answer = request({ op: "watch", slot: held.slot, name, args: args ?? null });
    Object.assign(held, { key, value: answer.pending ? undefined : answer.value, error: null });
  }
  if (held.error !== null) throw new Error(held.error);
  return held.value;
}

export function useAction(name) {
  if (owner === null) throw new Error("hooks run only while an App view renders");
  return async (args) => request({ op: "action", name, args: args ?? {} });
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
      component, top: new Node(null, null), turn: 0, dirty: true, fault: null, moved: true, handlers: 0, tracked: 0, follows: 0,
      cells: 0, first: null, look: false, tree: null, themes: [], asks: [], gone: [], pending: [], orders: [], spare: [],
      canvases: [], order: [], refs: [], effects: [], referred: new Set(), listeners: new Map(), slots: new Map(),
      timers: new Map(), observers: new Set(),
    };
  },
  notify() {
    const due = view.look;
    if (due) notify();
    return due;
  },
  settle() {
    if (view.fault && !view.dirty) throw view.fault.error;
    if (!view.dirty) return false;
    owner = null;
    try {
      view.tree = render();
      view.fault = null;
    } catch (error) {
      view.fault = { error };
      throw error;
    }
    return true;
  },
  broken: () => view.fault !== null,
  take() {
    const { tree, moved, turn, pending, timers } = view;
    if (tree !== null) Object.assign(view, { tree: null, moved: false });
    return {
      tree, moved: tree !== null && moved, turn, wait: pending.length > 0, asks: view.asks.splice(0),
      timers: [...timers].map(([id, { ms, again }]) => again ? [id, ms] : [id, ms, 1]),
    };
  },
  dispatch(id, value) {
    const held = view.listeners.get(id);
    if (!held) return fire(id);
    if (KIT.has(held.node.type)) return void held.node.props[held.name](value);
    const path = [];
    for (let node = held.node; node; node = node.parent) if (node.ids?.[held.name]) path.push([node.ids[held.name]]);
    return happen({ on: held.name, path, value: value !== null && typeof value === "object" ? value : { value } }, held.node);
  },
  step(step, turn) {
    const order = view.orders.find(([held]) => held === turn)?.[1];
    const target = order?.[step.target];
    return happen(step, target?.order >= 0 ? target : null);
  },
  find(turn, targets) {
    const order = view.orders.find(([held]) => held === turn)?.[1] ?? [];
    return targets.map((target) => order[target]?.order ?? -1);
  },
  measured(turn, boxes) {
    laid(boxes);
    flush(turn);
  },
  themed(themes) {
    view.themes = themes;
  },
  frame(index, info) {
    const node = view.canvases[index];
    if (!node) return null;
    const context = new Drawing2D(info.width, info.height);
    const held = view.themes[index] ?? {};
    const style = { getPropertyValue: (name) => held[name] ?? "" };
    node.props.draw(context, { ...info, style });
    return context.out;
  },
  push: (slot, value) => answered(slot, { value, error: null }),
  fail: (slot, error) => answered(slot, { error }),
};
