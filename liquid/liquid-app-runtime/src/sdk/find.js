const NAME = "-?[A-Za-z_\\u0080-\\uffff][\\w\\u0080-\\uffff-]*";
const PIECE = new RegExp(`^(?:([.#])(${NAME})|\\[\\s*([\\w-]+)\\s*(?:([~^$*|]?=)\\s*(?:"([^"]*)"|'([^']*)'|(${NAME}))\\s*)?\\]|:(scope|checked|disabled|enabled)(?![\\w-])|:not\\(\\s*)`);
const TAG = new RegExp(`^(?:\\*|${NAME})`);
const SOUGHT = new Map();
const JOINED = {
  "=": (own, value) => own === value,
  "~=": (own, value) => value !== "" && own.split(/\s+/).includes(value),
  "|=": (own, value) => own === value || own.startsWith(`${value}-`),
  "^=": (own, value) => value !== "" && own.startsWith(value),
  "$=": (own, value) => value !== "" && own.endsWith(value),
  "*=": (own, value) => value !== "" && own.includes(value),
};
const ALIAS = { class: "className", for: "htmlFor", tabindex: "tabIndex" };

function attributeOf(props, name) {
  const value = props[ALIAS[name] ?? name];
  return value === undefined || value === null || typeof value === "function" ? null : `${value === true && !WORDY.test(name) ? "" : value}`;
}

function selectorOf(text) {
  if (SOUGHT.has(text)) return SOUGHT.get(text);
  let rest = text.trim();
  const refuse = () => {
    throw new Error(`an App finds no elements by ${JSON.stringify(text)}; use tags, .class, #id, [name="value"], :scope, :checked, :disabled and :not(), joined by a space or >`);
  };
  const compound = () => {
    const tests = [];
    const tag = TAG.exec(rest)?.[0];
    if (tag) rest = rest.slice(tag.length);
    if (tag && tag !== "*") tests.push(["tag", tag.toLowerCase()]);
    for (let found = PIECE.exec(rest); found; found = PIECE.exec(rest)) {
      const [whole, mark, name, attribute, how, ...values] = found;
      rest = rest.slice(whole.length);
      if (mark) tests.push(mark === "#" ? ["[]", "id", "=", name] : ["[]", "class", "~=", name]);
      else if (attribute) tests.push(["[]", attribute, how, values.slice(0, 3).find((value) => value !== undefined)]);
      else if (values[3]) tests.push([values[3]]);
      else {
        tests.push(["not", compound()]);
        if (!(rest = rest.trimStart()).startsWith(")")) refuse();
        rest = rest.slice(1);
      }
    }
    return tag || tests.length > 0 ? tests : refuse();
  };
  const all = [];
  for (let next = ","; next === ",";) {
    const chain = [{ tests: compound(), child: false }];
    for (;;) {
      const [whole, join, end] = /^\s*(?:([>,])\s*|($))|^\s+/.exec(rest) ?? refuse();
      rest = rest.slice(whole.length);
      next = end === undefined ? join : undefined;
      if (end !== undefined || join === ",") break;
      chain.push({ tests: compound(), child: join === ">" });
    }
    all.push(chain.reverse());
  }
  if (SOUGHT.size > 1000) SOUGHT.clear();
  SOUGHT.set(text, all);
  return all;
}

function passes(node, props, tests, scope) {
  return tests.every(([kind, name, how, value]) => {
    switch (kind) {
      case "tag": return node.type.toLowerCase() === name;
      case "[]": {
        const own = attributeOf(props, name);
        return own !== null && (how === undefined || JOINED[how](own, value));
      }
      case "scope": return node === scope;
      case "checked": return node.own?.checked === true || node.type === "option" && handle(node).selected;
      case "disabled": case "enabled": return LISTED.has(node.type) && isOff(node) === (kind === "disabled");
      default: return !passes(node, props, name, scope);
    }
  });
}

function reaches(node, [{ tests, child }, ...rest], scope) {
  if (!passes(node, node.props, tests, scope)) return false;
  if (rest.length === 0) return true;
  for (let up = node.host; up; up = up.host) {
    if (reaches(up, rest, scope)) return true;
    if (child) return false;
  }
  return false;
}

const meets = (node, all, scope) => all.some((chain) => reaches(node, chain, scope));

function sought(selector) {
  if (FINDS.picks.length === 0) throw new Error('Liquid finds elements by a selector only when the App writes the call out; write element.querySelectorAll(".name")');
  return selectorOf(`${selector}`);
}

const shownNodes = () => (view?.orders.at(-1)?.[1] ?? []).filter((node) => node.order >= 0);

function found(selector, root) {
  const all = sought(selector);
  return shownNodes().filter((node) => node !== root && (!root || inside(node, root)) && meets(node, all, root));
}

function finds(text) {
  if (text === null) return FINDS.picks.push(null);
  try { FINDS.picks.push(selectorOf(text)); } catch { FINDS.picks.push([]); }
}

const awaited = (node, props) => FINDS.ids && props.id
  || FINDS.picks.some((all) => all === null || all.some(([{ tests }]) => passes(node, props, tests.filter(([kind]) => kind === "tag" || kind === "[]"))));
