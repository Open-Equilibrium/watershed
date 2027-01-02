const LIVE = words("input textarea select option optgroup button fieldset form details dialog");
const TICKS = words("checkbox radio"), PRESSED = words("submit reset button image");
const LISTED = words("input textarea select button output fieldset");
const turnsOff = (type) => LISTED.has(type) || type === "option" || type === "optgroup";
const FREE = words("range color file hidden submit reset button image checkbox radio");
const CHOICES = 500;
const RESTS = ["value", "checked"];

const kindOf = ({ type, props }) => type === "input" ? `${props.type ?? "text"}`.toLowerCase() : type;
const given = (value) => value !== undefined && value !== null;
const isTick = (node) => node.type === "input" && TICKS.has(kindOf(node));
const controls = (node, name) => given(node.props[name]) && (name === "checked" || node.type !== "option");
const isPick = (node) => node.type === "select";

const said = (node) => typeof node === "object" && node !== null ? (node.children ?? []).map(said).join("") : `${node}`;
const optionValue = (option) => `${option.props.value ?? said(option.out).replace(/\s+/g, " ").trim()}`;
const formOf = (node) => given(node.props.form)
  ? view.order.find((other) => other.type === "form" && other.props.id === node.props.form) ?? null
  : node.form;
const fieldsOf = (form) => view.order.filter((node) => LISTED.has(node.type) && formOf(node) === form);
const isRadio = (node) => node.type === "input" && kindOf(node) === "radio";
const groupName = (node) => JSON.stringify([node.props.name ?? node.order, formOf(node)?.order ?? -1]);
const grouped = (node) => view.order.filter((other) => isRadio(other) && groupName(other) === groupName(node));

function dwell(node, up) {
  Object.assign(node, { host: up, form: up?.type === "form" ? up : up?.form ?? null, pick: up && isPick(up) ? up : up?.pick ?? null, options: [], legend: null });
  if (node.type === "option") node.pick?.options.push(node);
  if (node.type === "legend" && up?.type === "fieldset") up.legend ??= node;
}

function inside(node, outer) {
  for (let up = node; up; up = up.host) if (up === outer) return true;
  return false;
}

function isOff(node) {
  if (node.props.disabled === true) return true;
  if (node.type === "option") return node.pick?.props.disabled === true || node.host.type === "optgroup" && node.host.props.disabled === true;
  if (!LISTED.has(node.type)) return false;
  for (let at = node, up = node.host; up; at = up, up = up.host) {
    if (up.type === "fieldset" && up.props.disabled === true && up.legend !== at) return true;
  }
  return false;
}

function chosen(node, wanted) {
  const { options } = node;
  const found = options.filter((option) => wanted.includes(optionValue(option)));
  if (node.props.multiple) return found;
  if (found.length > 0) return found.slice(0, 1);
  const open = (option) => option.props.disabled !== true && (option.host.type !== "optgroup" || option.host.props.disabled !== true);
  return node.props.size > 1 ? [] : options.filter(open).slice(0, 1);
}

const OWNED = words("input textarea select details dialog");
const startOf = (props) => props.value ?? props.defaultValue;
const listed = (value) => (Array.isArray(value) ? value : given(value) ? [value] : []).map(String);

function begin(node) {
  const { props } = node;
  if (node.own === null) node.own = { files: NO_FILES, text: "", checked: false, picked: [], half: false, dirty: false, touched: false, word: "", part: "", from: 0, to: 0, open: false, given: false, modal: false, back: null, said: "" };
  const { own } = node;
  if (node.type === "details" || node.type === "dialog") {
    if (own.given !== (props.open === true)) Object.assign(own, { given: props.open === true, open: props.open === true });
    return;
  }
  if (isPick(node)) {
    if (controls(node, "value")) own.picked = listed(props.value);
    else if (!own.dirty) own.picked = listed(props.defaultValue);
    return;
  }
  if (isTick(node)) {
    if (controls(node, "checked")) own.checked = props.checked === true;
    else if (!own.dirty) own.checked = props.defaultChecked === true;
    return;
  }
  if (isFile(node)) return controls(node, "value") ? setFiles(node, "") : undefined;
  if (!controls(node, "value") && own.dirty) return;
  const start = `${startOf(props) ?? ""}`;
  const wanted = kindOf(node) === "number" ? clean("number", props, start) : start;
  const held = valueOf(node);
  const numeric = kindOf(node) === "number" && held !== "" && wanted !== "" && Number(held) === Number(wanted);
  if (held !== wanted && !numeric || !controls(node, "value")) Object.assign(own, { text: wanted, part: "" });
}

function valueOf(node) {
  if (isPick(node)) return chosen(node, node.own.picked).map(optionValue)[0] ?? "";
  if (node.type === "option") return optionValue(node);
  if (isTick(node)) return `${node.props.value ?? "on"}`;
  if (!node.own || node.type !== "input" && node.type !== "textarea") return `${startOf(node.props) ?? ""}`;
  const kind = kindOf(node);
  if (kind === "file") return pathOf(node.own);
  return PRESSED.has(kind) || kind === "hidden" ? node.own.text : clean(kind, node.props, node.own.text);
}

function faultOf(node, groups) {
  const { props, own, type } = node;
  const kind = kindOf(node);
  if (!own || !["input", "textarea", "select"].includes(type) || PRESSED.has(kind) || kind === "hidden" || props.readOnly || isOff(node)) return null;
  if (own.word) return ["customError", own.word];
  const value = valueOf(node);
  if (kind === "file") return props.required && value === "" ? ["valueMissing", props.multiple ? "Please select one or more files." : "Please select a file."] : null;
  if (props.required && !FREE.has(kind) && value === "" && (kind !== "number" || own.text === "")) {
    return ["valueMissing", type === "select" ? "Please select an item in the list." : "Please fill out this field."];
  }
  if (kind === "checkbox" && props.required && !own.checked) return ["valueMissing", "Please check this box if you want to proceed."];
  if (kind === "radio") {
    const { required, checked } = groups?.get(groupName(node)) ?? radios(grouped(node));
    return required && !checked
      ? ["valueMissing", "Please select one of these options."] : null;
  }
  if (type === "select" || TICKS.has(kind)) return null;
  if (own.part) return ["badInput", "Please enter a valid value. The field is incomplete or has an invalid date."];
  if (value === "") return kind === "number" && own.text !== "" ? ["badInput", "Please enter a number."] : null;
  if (kind === "email" || kind === "url") {
    const problem = (kind === "email" && props.multiple ? value.split(",") : [value]).map((part) => mistyped(kind, part)).find(Boolean);
    if (problem) return ["typeMismatch", problem];
  }
  if (kind === "number" || MOMENTS.has(kind) || kind === "range") return outside(kind, amount(kind, value), steps({ ...props, type: kind }));
  if (type === "input" && props.pattern && kind !== "color") {
    let pattern = null;
    try { pattern = new RegExp(`^(?:${props.pattern})$`, "v"); } catch { return null; }
    if (!pattern.test(value)) return ["patternMismatch", "Please match the requested format."];
  }
  if (own.dirty && value.length < props.minLength) {
    return ["tooShort", `Please lengthen this text to ${props.minLength} characters or more (you are currently using ${value.length} character${value.length === 1 ? "" : "s"}).`];
  }
  if (own.dirty && value.length > props.maxLength) {
    return ["tooLong", `Please shorten this text to ${props.maxLength} characters or less (you are currently using ${value.length} characters).`];
  }
  return null;
}

const radios = (group) => ({ required: group.some(({ props }) => props.required), checked: group.some(({ own }) => own?.checked) });

function starts(node) {
  if (isTick(node)) return node.props.defaultChecked === true;
  if (node.type === "option") return node.pick !== null && listed(startOf(node.pick.props)).includes(optionValue(node));
  return sends(node) && node.form !== null && fieldsOf(node.form).find(sends) === node;
}

const rowsOf = ({ size, multiple }) => size > 1 || multiple && size > 0 ? Math.trunc(size) : multiple ? 4 : undefined;

function flagsOf(node, fault, off, holds, groups) {
  const { props, own, type } = node;
  const kind = kindOf(node);
  const flags = [];
  if (turnsOff(type)) flags.push(off ? "disabled" : "enabled");
  if (type === "form" || type === "fieldset") flags.push(holds ? "invalid" : "valid");
  if (starts(node)) flags.push("default");
  if (type === "details" || type === "dialog") flags.push(...own.open ? ["open"] : [], ...own.modal ? ["modal"] : []);
  if (type === "button" || !own || !["input", "textarea", "select"].includes(type)) return flags;
  const typed = type !== "select" && !FREE.has(kind);
  flags.push(typed && !off && !props.readOnly ? "read-write" : "read-only");
  if (kind !== "hidden" && !PRESSED.has(kind)) flags.push(props.required && kind !== "range" && kind !== "color" ? "required" : "optional");
  if (!off && !props.readOnly && kind !== "hidden" && !PRESSED.has(kind)) {
    flags.push(fault ? "invalid" : "valid");
    if (own.touched) flags.push(fault ? "user-invalid" : "user-valid");
    const { least, most } = kind === "number" || kind === "range" || MOMENTS.has(kind) ? steps({ ...props, type: kind }) : {};
    if (!Number.isNaN(least ?? NaN) || !Number.isNaN(most ?? NaN)) {
      flags.push(fault?.[0] === "rangeUnderflow" || fault?.[0] === "rangeOverflow" ? "out-of-range" : "in-range");
    }
  }
  if (typed && !MOMENTS.has(kind) && given(props.placeholder) && own.text === "") flags.push("placeholder-shown");
  if (kind === "checkbox" && own.half || kind === "radio" && !groups.get(groupName(node)).checked) flags.push("indeterminate");
  if (isTick(node) && own.checked) flags.push("checked");
  if (isPick(node) && rowsOf(props)) flags.push("-liquid-list");
  return flags;
}

function listOf({ type, props }) {
  if (type !== "input" || !given(props.list)) return undefined;
  return view.order.find((other) => other.type === "datalist" && other.props.id === props.list);
}

function marksOf(node) {
  if (!listOf(node)) return [];
  const rules = steps(node.props);
  const marks = choicesOf(node).map(([value]) => amount("range", value))
    .filter((value) => value >= rules.least && value <= rules.most && fits(value, rules))
    .map((value) => rules.most > rules.least ? (value - rules.least) / (rules.most - rules.least) : 0);
  return [part("-liquid-marks", [], { marks })];
}

function choicesOf(node) {
  const { type, props } = node;
  if (type !== "input" || !given(props.list)) return undefined;
  const list = listOf(node);
  return view.order.filter((node) => list && node.type === "option" && node.props.disabled !== true && inside(node, list))
    .slice(0, CHOICES).map((option) => [optionValue(option), `${option.props.label ?? said(option.out).trim()}`]);
}

function present() {
  view.stale = false;
  const live = view.order.filter((node) => LIVE.has(node.type));
  const groups = new Map(Object.entries(Object.groupBy(live.filter(isRadio), groupName)).map(([name, group]) => [name, radios(group)]));
  const picked = new Set(live.filter(isPick).flatMap((node) => chosen(node, node.own.picked)));
  const faults = new Map(live.map((node) => [node, faultOf(node, groups)]));
  const bad = live.filter((node) => faults.get(node));
  let changed = false;
  for (const node of live) {
    const off = isOff(node);
    const holds = node.type === "form" ? bad.some((other) => formOf(other) === node)
      : node.type === "fieldset" && bad.some((other) => inside(other, node));
    const flags = flagsOf(node, faults.get(node), off, holds, groups);
    const now = {};
    if (off) now.disabled = true;
    if (node.type === "details" || node.type === "dialog") Object.assign(now, { open: node.own.open, modal: view.layers.indexOf(node) + 1 || undefined });
    if (isFile(node)) now.value = shownFiles(node.own);
    else if (isTick(node)) Object.assign(now, { checked: node.own.checked, half: node.own.half || undefined });
    else if (isPick(node)) Object.assign(now, { value: valueOf(node), rows: rowsOf(node.props) });
    else if (node.type === "input" || node.type === "textarea") {
      const shown = kindOf(node) === "range" || kindOf(node) === "color" || MOMENTS.has(kindOf(node));
      Object.assign(now, { value: shown ? valueOf(node) : node.own.text, part: node.own.part || undefined, choices: choicesOf(node) });
    }
    if (picked.has(node)) {
      now.checked = true;
      flags.push("checked");
    }
    now.is = flags.join(" ");
    const text = JSON.stringify(now);
    changed ||= text !== node.shown;
    node.shown = text;
    node.out.now = now;
    node.out.children = partsOf(node, now);
  }
  return changed;
}

function write(node, value) {
  const { own } = node;
  own.dirty = Symbol();
  if (typeof value.checked === "boolean") tick(node, value.checked);
  else if (isPick(node)) own.picked = listed(value.values ?? value.value);
  else {
    Object.assign(own, { text: `${value.value ?? ""}`, part: `${value.part ?? ""}` });
    if (typeof value.from === "number") Object.assign(own, { from: value.from, to: value.to });
  }
  view.stale = true;
  if (RESTS.some((name) => controls(node, name))) view.restore.add(node);
}

function tick(node, checked) {
  if (checked && kindOf(node) === "radio") {
    for (const other of grouped(node)) {
      if (other === node || !other.own?.checked) continue;
      Object.assign(other.own, { checked: false, dirty: Symbol() });
      if (controls(other, "checked")) view.restore.add(other);
    }
  }
  Object.assign(node.own, { checked, dirty: Symbol(), half: false });
}

function restore() {
  for (const node of view.restore) if (node.order >= 0) begin(node);
  view.restore.clear();
}

class ValidityState {
  constructor(fault) {
    for (const name of ["valueMissing", "typeMismatch", "patternMismatch", "tooLong", "tooShort", "rangeUnderflow", "rangeOverflow", "stepMismatch", "badInput", "customError"]) {
      this[name] = fault?.[0] === name || fault?.[2] === name;
    }
    this.valid = fault === null;
  }
}
