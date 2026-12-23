const host = globalThis.__liquid_host;

export const Stack = "Stack", Row = "Row", Card = "Card", Heading = "Heading", Text = "Text", Button = "Button";
export const TextField = "TextField", NumberField = "NumberField", DateField = "DateField", Select = "Select";
export const Checkbox = "Checkbox", Segments = "Segments", Table = "Table", Drawing = "Drawing", Rect = "Rect";
export const Circle = "Circle", Line = "Line", Path = "Path", Label = "Label";
const KIT = new Set([Stack, Row, Card, Heading, Text, Button, TextField, NumberField, DateField, Select, Checkbox,
  Segments, Table, Drawing, Rect, Circle, Line, Path, Label]);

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

function request(op) {
  const reply = JSON.parse(host(JSON.stringify(op)));
  if (!reply.ok) throw new Error(reply.message);
  return reply.value;
}

const kind = (name) => () => ({ kind: name });
export const text = kind("text"), number = kind("number"), date = kind("date"), checkbox = kind("checkbox");
export const file = kind("file"), button = kind("button"), connection = kind("connection");
export const select = (options, { several = false } = {}) => ({ kind: "select", options: [...options], several });
export const formula = (expression) => ({ kind: "formula", formula: expression });
export const link = (target, { several = true } = {}) => ({ kind: "link", table: target.name, several });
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
      const props = Object.fromEntries(Object.entries(child.props).map(([key, value]) => {
        if (typeof value !== "function") return [key, value];
        state.handlers.set(++state.handlerCount, value);
        return [key, { handler: state.handlerCount }];
      }));
      out.push({ type: child.type, props, children: encode(child.children, state, []) });
    }
  }
  return out;
}

function render() {
  view.index = 0;
  view.handlers = new Map();
  const root = encode([view.component()], view, []);
  if (root.length !== 1 || typeof root[0] !== "object") throw new Error("a view renders exactly one root element");
  return root[0];
}

function entry(slot) {
  const found = current().queries[slot];
  if (!found) throw new Error(`the view has no query at slot ${slot}`);
  return found;
}

globalThis.__liquid_view = {
  mount(component) {
    view = { component, index: 0, values: [], queries: [], handlers: new Map(), handlerCount: 0 };
    return render();
  },
  async dispatch(handler, value) {
    const fn = view?.handlers.get(handler);
    if (!fn) throw new Error(`the view has no handler ${handler}`);
    await fn(value);
    return render();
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
