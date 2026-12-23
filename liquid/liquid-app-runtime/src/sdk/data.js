const host = globalThis.__liquid_host;

function request(op) {
  const reply = JSON.parse(host(JSON.stringify(op)));
  if (!reply.ok) throw Object.assign(new Error(reply.message), { refused: true });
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

