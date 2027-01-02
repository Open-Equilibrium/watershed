const entry = (value) => value instanceof File ? value : `${value}`;
class FormData {
  #held = [];
  constructor(form, submitter) {
    if (form === undefined) return;
    const node = nodeOf(form);
    if (node.type !== "form") throw new Error("new FormData takes a <form>, for example event.currentTarget");
    const sender = submitter ? nodeOf(submitter) : null;
    for (const field of fieldsOf(node)) for (const value of sentBy(field, sender)) this.append(field.props.name, value);
  }
  append(name, value) { this.#held.push([`${name}`, entry(value)]); }
  delete(name) { this.#held = this.#held.filter(([held]) => held !== `${name}`); }
  get(name) { return this.getAll(name)[0] ?? null; }
  getAll(name) { return this.#held.filter(([held]) => held === `${name}`).map(([, value]) => value); }
  has(name) { return this.getAll(name).length > 0; }
  set(name, value) {
    const at = this.#held.findIndex(([held]) => held === `${name}`);
    this.delete(name);
    this.#held.splice(at < 0 ? this.#held.length : at, 0, [`${name}`, entry(value)]);
  }
  forEach(run) { for (const [name, value] of this) run(value, name, this); }
  entries() { return this.#held.map((pair) => [...pair]).values(); }
  keys() { return this.#held.map(([name]) => name).values(); }
  values() { return this.#held.map(([, value]) => value).values(); }
  [Symbol.iterator]() { return this.entries(); }
}
globalThis.FormData = FormData;

function sentBy(node, sender) {
  const { type, props, own } = node;
  if (!props.name || isOff(node) || type === "output" || type === "fieldset") return [];
  if (type === "button" || PRESSED.has(kindOf(node))) return node === sender ? [`${props.value ?? ""}`] : [];
  if (isTick(node)) return own.checked ? [valueOf(node)] : [];
  if (isFile(node)) return own.files.length > 0 ? [...own.files] : nameless();
  if (isPick(node)) return chosen(node, own.picked).filter((option) => !isOff(option)).map(optionValue);
  return [valueOf(node)];
}

const sends = (node) => node.type === "button" ? (node.props.type ?? "submit") === "submit" : node.type === "input" && ["submit", "image"].includes(kindOf(node));
const resets = (node) => (node.type === "button" || node.type === "input") && node.props.type === "reset";

function check(form) {
  const bad = fieldsOf(form).filter((node) => faultOf(node));
  return bad.filter((node) => !emit("onInvalid", node).defaultPrevented);
}

function report(node) {
  if (!node) return;
  ask(node, "focus");
  const [flaw, message] = faultOf(node);
  ask(node, "report", flaw === "patternMismatch" && node.props.title ? `${message}\n${node.props.title}` : message);
}

function submit(form, sender) {
  if (!form.props.noValidate && !sender?.props.formNoValidate) {
    for (const node of fieldsOf(form)) if (node.own) node.own.touched = true;
    view.stale = true;
    const open = fieldsOf(form).some((node) => faultOf(node));
    if (open) return report(check(form)[0]);
  }
  const event = emit("onSubmit", form, { submitter: sender ? handle(sender) : null });
  if (event.defaultPrevented) return;
  const act = sender?.props.formAction ?? form.props.action;
  if (typeof act === "function") return perform(act, form, sender);
  const dialog = form.props.method === "dialog" ? form.host : null;
  for (let up = dialog; up; up = up.host) if (up.type === "dialog") return shut(up, sender?.props.value);
}

async function perform(act, form, sender) {
  const submitted = new Map(fieldsOf(form).map(node => [node, node.own?.dirty]));
  await act(new FormData(handle(form), sender && handle(sender)));
  if (form.order >= 0) blank(form, submitted);
}

function blank(form, submitted) {
  for (const node of fieldsOf(form)) {
    if (!node.own || submitted && submitted.get(node) !== node.own.dirty) continue;
    Object.assign(node.own, { files: NO_FILES, dirty: false, touched: false, half: false, part: "" });
    begin(node);
  }
  view.stale = true;
}

function reset(form) {
  if (!emit("onReset", form).defaultPrevented) blank(form);
}

function enter(node) {
  const form = formOf(node);
  if (!form) return;
  const fields = fieldsOf(form);
  const button = fields.find(sends);
  if (button) return isOff(button) ? undefined : press(button, {});
  const lines = fields.filter((field) => field.type === "input" && !FREE.has(kindOf(field)));
  if (lines.length <= 1) submit(form, null);
}

const HANDLED = words("button input select textarea summary");

function press(node, value, path) {
  if (isOff(node) && LISTED.has(node.type) && node.type !== "fieldset") return false;
  const tickable = isTick(node) && !isOff(node);
  const before = tickable ? grouped(node).map((other) => [other, other.own.checked]) : [];
  const [checked, half] = [node.own?.checked, node.own?.half];
  const turned = tickable && (kindOf(node) === "checkbox" || !checked);
  if (turned) {
    tick(node, kindOf(node) === "radio" || !checked);
    if (controls(node, "checked")) view.restore.add(node);
    view.stale = true;
  }
  const event = emit("onClick", node, value, path);
  if (event.defaultPrevented) {
    for (const [other, was] of before) other.own.checked = was;
    if (tickable) Object.assign(node.own, { checked, half });
    return true;
  }
  if (turned) {
    emit("onChange", node);
    emit("onInput", node);
  } else activate(node);
  return false;
}

function activate(node) {
  for (let at = node; at; at = at.host) {
    if (at.type === "label") {
      const field = at.props.htmlFor === undefined ? view.order.find((other) => LISTED.has(other.type) && other.type !== "fieldset" && inside(other, at))
        : view.order.find((other) => LISTED.has(other.type) && other.props.id === at.props.htmlFor);
      return field && field !== node ? void press(field, {}) : undefined;
    }
    if (isFile(at)) return isOff(at) ? undefined : openFiles(at);
    if (at.type === "summary" && at.host?.type === "details") return setOpen(at.host, !at.host.own.open);
    if (at.type === "a" && at.props.href !== undefined) return travel(`${at.props.href}`);
    if (!HANDLED.has(at.type)) continue;
    if (isOff(at)) return;
    const form = formOf(at);
    if (form && sends(at)) return void later(() => form.order >= 0 && submit(form, at));
    if (form && resets(at)) return void later(() => form.order >= 0 && reset(form));
    return;
  }
}

function travel(address) {
  if (!address.startsWith("#")) return;
  let name = address.slice(1);
  try { name = decodeURIComponent(name); } catch {}
  const named = view.order.find((node) => `${node.props.id ?? ""}` === name) ?? view.order.find((node) => node.type === "a" && node.props.name === name);
  const place = name === "" ? view.order[0] : named ?? (name.toLowerCase() === "top" ? view.order[0] : undefined);
  if (!place) return;
  for (let up = place.host; up; up = up.host) if (up.type === "details") setOpen(up, true);
  ask(place, "reveal", "start", "nearest", false);
  ask(place, "focus");
}

function setOpen(node, open) {
  if (node.own.open === open) return;
  node.own.open = open;
  view.stale = true;
  later(() => emit("onToggle", node, { oldState: open ? "closed" : "open", newState: open ? "open" : "closed" }));
  if (open && node.props.name) {
    for (const other of view.order) if (other !== node && other.type === "details" && other.props.name === node.props.name) setOpen(other, false);
  }
}
