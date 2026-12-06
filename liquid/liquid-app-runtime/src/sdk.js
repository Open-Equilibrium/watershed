const host = globalThis.__liquid_host;

const KIT = new Set([
  "Stack", "Row", "Card", "Heading", "Text", "Button", "TextField", "NumberField", "DateField",
  "Select", "Checkbox", "Segments", "Table", "Drawing", "Rect", "Circle", "Line", "Path", "Label",
]);

export const Fragment = Symbol.for("liquid.fragment");

export function h(type, props, ...children) {
  if (typeof type === "string") {
    if (!KIT.has(type)) throw new Error(`unknown element ${type}: the App kit has no such element`);
    if (props && ("className" in props || "style" in props)) {
      throw new Error("className and style are not App kit props; use the kit's props");
    }
  }
  return { type, props: props ?? {}, children };
}

export const Stack = "Stack";
export const Row = "Row";
export const Card = "Card";
export const Heading = "Heading";
export const Text = "Text";
export const Button = "Button";
export const TextField = "TextField";
export const NumberField = "NumberField";
export const DateField = "DateField";
export const Select = "Select";
export const Checkbox = "Checkbox";
export const Segments = "Segments";
export const Table = "Table";
export const Drawing = "Drawing";
export const Rect = "Rect";
export const Circle = "Circle";
export const Line = "Line";
export const Path = "Path";
export const Label = "Label";

function request(op) {
  const reply = JSON.parse(host(JSON.stringify(op)));
  if (!reply.ok) throw new Error(reply.message);
  return reply.value;
}

const field = (kind, extra) => ({ kind, ...extra });

export const text = () => field("text", {});
export const number = () => field("number", {});
export const date = () => field("date", {});
export const checkbox = () => field("checkbox", {});
export const file = () => field("file", {});
export const button = () => field("button", {});
export const select = (options) => field("select", { options: [...options] });
export const formula = (expression) => field("formula", { formula: expression });
export const link = (target) => field("link", { table: target.name });
export const connection = () => ({ kind: "connection" });

export function table(name, fields) {
  return { name, fields };
}

export function query(fn) {
  return { fn };
}

export function action(spec, fn) {
  return { fn, description: spec.description, args: spec.args ?? {} };
}

function described(fields) {
  return Object.entries(fields ?? {}).map(([name, spec]) => ({ name, ...spec }));
}

function database() {
  return {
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
}

export function app(spec) {
  const queries = {};
  for (const [name, declared] of Object.entries(spec.queries ?? {})) {
    queries[name] = (args) => declared.fn(database(), args);
  }
  const actions = {};
  for (const [name, declared] of Object.entries(spec.actions ?? {})) {
    actions[name] = (args) => declared.fn(database(), args);
  }
  const declaration = {
    tables: Object.values(spec.tables ?? {}).map((declared) => ({
      name: declared.name,
      fields: described(declared.fields),
    })),
    connections: Object.keys(spec.connections ?? {}),
    queries: Object.keys(queries),
    actions: Object.entries(spec.actions ?? {}).map(([name, declared]) => ({
      name,
      description: declared.description,
      args: described(declared.args),
    })),
  };
  return { declaration, queries, actions };
}

let view = null;

function current() {
  if (view === null) throw new Error("hooks run only while an App view renders");
  return view;
}

export function useState(initial) {
  const state = current();
  const slot = state.index++;
  if (!(slot in state.values)) {
    state.values[slot] = typeof initial === "function" ? initial() : initial;
  }
  const set = (next) => {
    state.values[slot] = typeof next === "function" ? next(state.values[slot]) : next;
  };
  return [state.values[slot], set];
}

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
  return (args) => {
    try {
      return Promise.resolve(request({ op: "action", name, args: args ?? {} }));
    } catch (error) {
      return Promise.reject(error);
    }
  };
}

function encodeProps(props, state) {
  const out = {};
  for (const [key, value] of Object.entries(props)) {
    if (typeof value === "function") {
      const handler = ++state.handlerCount;
      state.handlers.set(handler, value);
      out[key] = { handler };
    } else {
      out[key] = value;
    }
  }
  return out;
}

function encodeChildren(children, state, out) {
  for (const child of children) {
    if (child === null || child === undefined || typeof child === "boolean") continue;
    if (Array.isArray(child)) encodeChildren(child, state, out);
    else if (typeof child !== "object") out.push(child);
    else if (child.type === Fragment) encodeChildren(child.children, state, out);
    else if (typeof child.type === "function") {
      encodeChildren([child.type({ ...child.props, children: child.children })], state, out);
    } else {
      out.push({ type: child.type, props: encodeProps(child.props, state), children: encodeChildren(child.children, state, []) });
    }
  }
  return out;
}

function render() {
  view.index = 0;
  view.handlers = new Map();
  const root = encodeChildren([view.component()], view, []);
  if (root.length !== 1 || typeof root[0] !== "object") {
    throw new Error("a view renders exactly one root element");
  }
  return root[0];
}

globalThis.__liquid_view = {
  mount(component) {
    view = { component, index: 0, values: [], queries: [], handlers: new Map(), handlerCount: 0 };
    return render();
  },
  dispatch(handler, value) {
    const fn = view?.handlers.get(handler);
    if (!fn) throw new Error(`the view has no handler ${handler}`);
    return (async () => {
      await fn(value);
      return render();
    })();
  },
  push(slot, value) {
    const entry = current().queries[slot];
    if (!entry) throw new Error(`the view has no query at slot ${slot}`);
    entry.value = value;
    entry.error = null;
    return render();
  },
  fail(slot, message) {
    const entry = current().queries[slot];
    if (!entry) throw new Error(`the view has no query at slot ${slot}`);
    entry.error = message;
    return render();
  },
};
