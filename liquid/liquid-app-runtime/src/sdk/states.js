const holder = (element, ...types) => {
  const node = nodeOf(element);
  return types.includes(node.type) ? node : null;
};
const asked = (element, name, ...types) => {
  const node = holder(element, ...types);
  if (!node) throw new Error(`<${nodeOf(element).type}> has no ${name}; it belongs to <${types.join(">, <")}>`);
  return node;
};
const FIELDS = ["input", "textarea", "select"], TEXTS = ["input", "textarea"], CHECKED = ["form", ...FIELDS, "button", "fieldset"];
const change = (node, value) => {
  write(node, node.type === "input" && typeof value.value === "string" ? { value: clean(kindOf(node), node.props, value.value) } : value);
  view.restore.delete(node);
};
const pickText = (element, from, to) => {
  const node = asked(element, "setSelectionRange", ...TEXTS);
  const most = node.own.text.length;
  const [start, end] = [from, to].map((at) => Math.min(Math.max(Number(at) || 0, 0), most));
  Object.assign(node.own, { from: Math.min(start, end), to: end });
  ask(node, "select", node.own.from, node.own.to);
};
const flawed = (element, loud) => {
  const node = asked(element, "checkValidity", ...CHECKED);
  const all = node.type === "form" ? check(node) : node.own && faultOf(node) && !emit("onInvalid", node).defaultPrevented ? [node] : [];
  const fine = node.type === "form" ? !fieldsOf(node).some((field) => faultOf(field)) : !node.own || !faultOf(node);
  if (loud) report(all[0]);
  return fine;
};
const numeric = (node) => ({ ...node.props, type: kindOf(node) });

const STATES = {
  value: {
    get() {
      const node = nodeOf(this);
      return LISTED.has(node.type) || node.type === "option" ? valueOf(node) : node.props.value ?? "";
    },
    set(value) {
      const node = asked(this, "value", ...FIELDS);
      if (isFile(node)) setFiles(node, `${value ?? ""}`);
      else change(node, { value: `${value ?? ""}` });
    },
  },
  files: {
    get() { return isFile(nodeOf(this)) ? nodeOf(this).own.files : null; },
    set(_) { throw new Error(CHOICE_ONLY); },
  },
  defaultValue: { get() { return `${startOf(asked(this, "defaultValue", ...TEXTS).props) ?? ""}`; } },
  checked: {
    get() { return nodeOf(this).own?.checked === true; },
    set(checked) { change(asked(this, "checked", "input"), { checked: checked === true }); },
  },
  indeterminate: {
    get() { return nodeOf(this).own?.half === true; },
    set(half) {
      asked(this, "indeterminate", "input").own.half = half === true;
      view.stale = true;
    },
  },
  valueAsNumber: {
    get() { return amount(kindOf(nodeOf(this)), valueOf(nodeOf(this))); },
    set(value) {
      const node = asked(this, "valueAsNumber", "input");
      change(node, { value: Number.isNaN(value) ? "" : written(kindOf(node), value) });
    },
  },
  valueAsDate: {
    get() {
      const node = nodeOf(this);
      const at = amount(kindOf(node), valueOf(node));
      return ["date", "time", "week"].includes(kindOf(node)) && !Number.isNaN(at) ? new Date(at) : null;
    },
  },
  selectionStart: { get() { return holder(this, ...TEXTS)?.own.from ?? null; }, set(at) { pickText(this, at, Math.max(at, nodeOf(this).own.to)); } },
  selectionEnd: { get() { return holder(this, ...TEXTS)?.own.to ?? null; }, set(at) { pickText(this, Math.min(at, nodeOf(this).own.from), at); } },
  options: { get() { return asked(this, "options", "select").options.map(handle); } },
  selectedOptions: { get() { return chosen(asked(this, "selectedOptions", "select"), nodeOf(this).own.picked).map(handle); } },
  selectedIndex: {
    get() {
      const node = asked(this, "selectedIndex", "select");
      return node.options.indexOf(chosen(node, node.own.picked)[0]);
    },
    set(at) {
      const node = asked(this, "selectedIndex", "select");
      change(node, { values: node.options.slice(at, at + 1).map(optionValue) });
    },
  },
  selected: { get() { return chosen(asked(this, "selected", "option").pick, nodeOf(this).pick.own.picked).includes(nodeOf(this)); } },
  text: { get() { return said(asked(this, "text", "option").out).trim(); } },
  form: { get() { return formOf(nodeOf(this)) ? handle(formOf(nodeOf(this))) : null; } },
  elements: {
    get() {
      const all = fieldsOf(asked(this, "elements", "form")).filter((node) => kindOf(node) !== "image").map(handle);
      for (const element of all.toReversed()) {
        for (const name of [element.name, element.id]) if (name && !(name in Array.prototype)) all[name] = element;
      }
      return all;
    },
  },
  required: { get() { return nodeOf(this).props.required === true; } },
  open: { get() { return nodeOf(this).own?.open === true; }, set(open) { setOpen(asked(this, "open", "details"), open === true); } },
  returnValue: { get() { return nodeOf(this).own?.said ?? ""; }, set(value) { asked(this, "returnValue", "dialog").own.said = `${value}`; } },
  willValidate: { get() { return holder(this, ...FIELDS) !== null && !isOff(nodeOf(this)) && !nodeOf(this).props.readOnly; } },
  validity: { get() { return new ValidityState(faultOf(asked(this, "validity", ...FIELDS))); } },
  validationMessage: { get() { return faultOf(nodeOf(this))?.[1] ?? ""; } },
};
for (const [name, state] of Object.entries(STATES)) Object.defineProperty(AppElement.prototype, name, state);

Object.assign(AppElement.prototype, {
  select() { pickText(this, 0, asked(this, "select", ...TEXTS).own.text.length); },
  setSelectionRange(from, to) { pickText(this, from, to); },
  checkValidity() { return flawed(this, false); },
  reportValidity() { return flawed(this, true); },
  setCustomValidity(message) {
    asked(this, "setCustomValidity", ...FIELDS).own.word = `${message ?? ""}`;
    view.stale = true;
  },
  stepUp(count = 1) {
    const node = asked(this, "stepUp", "input");
    change(node, { value: stepped(numeric(node), valueOf(node), count) });
  },
  stepDown(count = 1) { this.stepUp(-count); },
  showPicker() {
    const node = asked(this, "showPicker", "input", "select");
    if (isFile(node)) throw new Error(PRESS_ONLY);
    ask(node, "picker");
  },
  reset() { reset(asked(this, "reset", "form")); },
  requestSubmit(sender) { submit(asked(this, "requestSubmit", "form"), sender ? nodeOf(sender) : null); },
  show() { show(nodeOf(this), false); },
  showModal() { show(nodeOf(this), true); },
  close(value) { shut(asked(this, "close", "dialog"), value); },
});
