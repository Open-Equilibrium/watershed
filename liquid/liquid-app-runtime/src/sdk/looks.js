const MOST_LOOKS = 100;

function worn(node) {
  const given = node.props.style ?? {};
  const made = { ...given };
  for (const [key, { value, base }] of node.looks) {
    if (given[key] !== base) node.looks.delete(key);
    else if (value === "") delete made[key];
    else made[key] = value;
  }
  return made;
}

function wear(node, key, given) {
  const value = brief(`${given ?? ""}`.trim());
  if (node.order < 0 || value !== "" && !verify(node.type, key, value)) return;
  const looks = node.looks ??= new Map();
  const held = looks.get(key);
  if ((held?.value ?? node.props.style?.[key] ?? "") === value) return;
  if (!held && looks.size >= MOST_LOOKS) throw new Error(`element.style takes at most ${MOST_LOOKS} properties; write the others in a .css file`);
  looks.set(key, { value, base: held ? held.base : node.props.style?.[key] });
  node.out.props.style = worn(node);
  view.stale = view.told = true;
}

const STYLE = {
  getPropertyValue: (node) => (name) => wornAt(node, `${name}`),
  setProperty: (node) => (name, value, priority) => {
    if (priority) throw new Error("setProperty() takes a name and a value; write !important in the stylesheet");
    wear(node, kebab(`${name}`), value);
  },
  removeProperty: (node) => (name) => {
    const old = wornAt(node, `${name}`);
    wear(node, kebab(`${name}`), "");
    return old;
  },
};
const wornAt = (node, name) => (node.looks ? worn(node) : node.props.style ?? {})[kebab(name)] ?? "";
const named = (key) => {
  if (key === "cssText") throw new Error("element.style has no cssText; set each property, for example element.style.color");
  return key === "cssFloat" ? "float" : key;
};

const styleOf = (node) => node.styled ??= new Proxy({}, {
  get(_, key) {
    if (typeof key === "symbol") return undefined;
    return Object.hasOwn(STYLE, key) ? STYLE[key](node) : wornAt(node, named(key));
  },
  set(_, key, value) {
    if (typeof key === "symbol") return false;
    wear(node, kebab(named(key)), value);
    return true;
  },
});
