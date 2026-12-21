const part = (name, children = [], props = {}) => ({ type: `::${name}`, props, children });
const EDIT = "-webkit-datetime-edit";
const EMPTY = { month: "mm", day: "dd", year: "yyyy", hour: "--", minute: "--", second: "--", millisecond: "---", ampm: "--", week: "--" };
const WIDEST = { month: ["00"], day: ["00"], year: ["000000"], hour: ["00"], minute: ["00"], second: ["00"], millisecond: ["000"], ampm: ["AM", "PM"], week: ["00"] };
const PRESS_TEXT = { submit: "Submit", reset: "Reset" };

function timed({ min, step }, text) {
  const precise = [text, min].map((given) => /T?\d\d:\d\d(?::(\d\d)(?:\.(\d+))?)?$/.exec(`${given ?? ""}`) ?? []);
  const size = Number(step) > 0 ? Number(step) * 1000 : 60000;
  const parts = precise.some(([, , part]) => Number(part) > 0) || size % 1000 !== 0;
  const seconds = parts || precise.some(([, second]) => Number(second) > 0) || size % 60000 !== 0;
  return ["hour", ":", "minute", ...seconds ? [":", "second"] : [], ...parts ? [".", "millisecond"] : [], " ", "ampm"];
}

const DATED = ["month", "/", "day", "/", "year"];
const layoutOf = (kind, props, text) => {
  switch (kind) {
    case "date": return DATED;
    case "time": return timed(props, text);
    case "month": return ["month", " ", "year"];
    case "week": return ["Week ", "week", ", ", "year"];
    default: return [...DATED, ", ", ...timed(props, text)];
  }
};

function fieldsIn(kind, text, half) {
  if (half) return Object.fromEntries(half.split(";").map((pair) => pair.split("=")));
  const [, year, month, day, week] = /^(\d{4,6})-(?:(\d\d)(?:-(\d\d))?|W(\d\d))/.exec(text) ?? [];
  const [, hour, minute, second = "0", rest = "0"] = /(\d\d):(\d\d)(?::(\d\d)(?:\.(\d+))?)?$/.exec(text) ?? [];
  const clock = hour && { hour: `${hour % 12 || 12}`, minute, second, millisecond: rest.padEnd(3, "0"), ampm: hour < 12 ? "AM" : "PM" };
  return { year, month, day, week, ...clock };
}

function momentParts(node, text) {
  const kind = kindOf(node);
  const held = fieldsIn(kind, text, node.own.part);
  const named = kind === "month";
  const spelled = { month: named ? "---------" : EMPTY.month, year: kind === "month" || kind === "week" ? "----" : EMPTY.year };
  const order = layoutOf(kind, node.props, text);
  const shown = (name) => {
    const value = held[name];
    if (!value) return spelled[name] ?? EMPTY[name];
    if (name === "month" && named) return MONTHS[value - 1];
    return name === "ampm" ? value : value.padStart(WIDEST[name][0].length === 6 ? 4 : WIDEST[name][0].length, "0");
  };
  const fields = order.map((name) => name in EMPTY
    ? part(`${EDIT}-${name}-field`, [shown(name)], { field: name, value: held[name] || undefined })
    : part(`${EDIT}-text`, [name]));
  const widest = order.filter((name) => name in EMPTY).map((name) => [spelled[name] ?? EMPTY[name], ...name === "month" && named ? MONTHS : WIDEST[name]]);
  const plain = order.filter((name) => !(name in EMPTY)).join("");
  return [
    part("-liquid-row", [
      part(EDIT, [part("-liquid-size", [], { widest, plain }), part(`${EDIT}-fields-wrapper`, fields)]),
      part("-webkit-calendar-picker-indicator", [], { type: kind }),
    ]),
  ];
}

function partsOf(node, now) {
  const kind = kindOf(node);
  if (node.type === "optgroup") return [part("-liquid-label", [`${node.props.label ?? ""}`]), ...node.inner];
  if (node.type === "option" && node.props.label) return [`${node.props.label}`];
  if (node.type !== "input") return node.inner;
  if (MOMENTS.has(kind)) return momentParts(node, now.value);
  switch (kind) {
    case "submit": case "reset": case "button": {
      const text = `${node.props.value ?? PRESS_TEXT[kind] ?? ""}`;
      return text ? [text] : [part("-liquid-editor")];
    }
    case "color": return [part("-webkit-color-swatch-wrapper", [part("-webkit-color-swatch", [], { style: { "background-color": now.value } })])];
    case "number": return lined(part("-webkit-inner-spin-button"));
    case "search": return lined(part("-webkit-search-cancel-button", [], now.value ? {} : { style: { visibility: "hidden" } }));
    default: return [];
  }
}

const lined = (last) => [part("-liquid-size"), part("-liquid-row", [part("-liquid-editor"), last])];
