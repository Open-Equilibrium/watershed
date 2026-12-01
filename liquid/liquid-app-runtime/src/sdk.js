const host = globalThis.__liquid_host;

export function h(type, props, ...children) {
  return { type, props: props ?? {}, children };
}

export const Fragment = Symbol.for("liquid.fragment");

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
    queries[name] = () => declared.fn(database());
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
