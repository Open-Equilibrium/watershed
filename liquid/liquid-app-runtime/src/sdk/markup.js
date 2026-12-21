const css = globalThis.__liquid_css;

export const Stack = "Stack", Row = "Row", Card = "Card", Heading = "Heading", Text = "Text", Button = "Button";
export const TextField = "TextField", NumberField = "NumberField", DateField = "DateField", Select = "Select";
export const Checkbox = "Checkbox", Segments = "Segments", Table = "Table", Drawing = "Drawing", Rect = "Rect";
export const Circle = "Circle", Line = "Line", Path = "Path", Label = "Label";
const KIT = new Set([Stack, Row, Card, Heading, Text, Button, TextField, NumberField, DateField, Select, Checkbox,
  Segments, Table, Drawing, Rect, Circle, Line, Path, Label]);

export const Fragment = Symbol.for("liquid.fragment");

const words = (text) => new Set(text.split(" "));
const SHAPES = words("svg g path rect circle ellipse line polyline polygon text defs linearGradient radialGradient stop marker");
const TAGS = words("div span p h1 h2 h3 h4 h5 h6 ul ol li dl dt dd button input textarea select option label img br hr strong b em i u s del small sub sup code pre kbd samp mark cite blockquote section article header footer main nav aside form figure figcaption fieldset address canvas progress meter time");
const HINTS = {
  a: "Apps cannot open addresses; use <button onClick>", table: "use display: grid, or the Table component",
  tr: "use display: grid, or the Table component", td: "use display: grid, or the Table component",
  style: "put CSS in a .css file and import it", link: "import \"./styles.css\" in ui.tsx", script: "import the file in ui.tsx",
  iframe: "Apps cannot show web pages", video: "video is not supported yet; animate with @keyframes or <canvas>",
  audio: "sound is not supported yet", use: "write the shape where you need it", clipPath: "use the CSS property clip-path",
  mask: "use the CSS property mask-image", filter: "use the CSS property filter", pattern: "use a CSS background",
  tspan: "write one <text> for each part", dialog: "use a <div> with position: absolute", details: "use useState and a <button>",
};
const COMMON = words("ref className style id title role tabIndex key hidden");
const EVENTS = words("onClick onDoubleClick onPointerDown onPointerMove onPointerUp onPointerEnter onPointerLeave onKeyDown onKeyUp onChange onInput onFocus onBlur onWheel onSubmit");
const PROPS = {
  img: words("src alt width height"), canvas: words("width height draw animate"), label: words("htmlFor"), time: words("dateTime"),
  input: words("autoFocus type value checked placeholder min max step disabled name defaultValue"), option: words("value disabled"),
  textarea: words("autoFocus value placeholder rows disabled name"), select: words("autoFocus value disabled name"),
  button: words("autoFocus disabled type name value"), progress: words("value max"), meter: words("value max min"), ol: words("start"),
};
const SHAPE = words("d x y x1 y1 x2 y2 cx cy r rx ry width height viewBox preserveAspectRatio points transform fill stroke strokeWidth strokeLinecap strokeLinejoin strokeDasharray strokeDashoffset strokeMiterlimit fillOpacity strokeOpacity fillRule clipRule opacity textAnchor dominantBaseline fontSize fontWeight fontFamily letterSpacing offset stopColor stopOpacity gradientUnits gradientTransform spreadMethod fx fy dx dy pathLength vectorEffect xmlns markerStart markerMid markerEnd markerWidth markerHeight markerUnits refX refY orient paintOrder shapeRendering");
const PROP_HINTS = {
  class: "use className", for: "use htmlFor", onclick: "use onClick", href: "Apps cannot open addresses; use onClick",
  dangerouslySetInnerHTML: "write the elements as TSX", autofocus: "use autoFocus",
  onMouseEnter: "use onPointerEnter or :hover", onMouseLeave: "use onPointerLeave or :hover", onMouseDown: "use onPointerDown",
  onMouseMove: "use onPointerMove", onMouseUp: "use onPointerUp", onTouchStart: "use onPointerDown", onPress: "use onClick",
  onScroll: "read scrollTop from a ref, or watch an element with IntersectionObserver",
};
const INPUTS = words("text number password search email tel checkbox radio range");
const UNITLESS = words("opacity zIndex flex flexGrow flexShrink order fontWeight lineHeight lineClamp WebkitLineClamp gridRow gridColumn gridRowStart gridRowEnd gridColumnStart gridColumnEnd gridArea aspectRatio scale strokeWidth fillOpacity strokeOpacity animationIterationCount strokeDashoffset strokeDasharray");
const PAINT = words("fill stroke strokeWidth strokeLinecap strokeLinejoin strokeDasharray strokeDashoffset fillOpacity strokeOpacity fillRule opacity textAnchor fontSize fontWeight fontFamily stopColor stopOpacity markerStart markerMid markerEnd strokeMiterlimit clipRule vectorEffect dominantBaseline letterSpacing paintOrder shapeRendering");
const checked = new Map();

const kebab = (name) => name.startsWith("--") ? name
  : name.replace(/[A-Z]/g, (letter) => "-" + letter.toLowerCase()).replace(/^(webkit|moz|ms)-/, "-$1-");

function inline(tag, style) {
  if (style === null || typeof style !== "object") throw new Error(`<${tag}> style is an object, for example style={{ color: "red" }}`);
  const made = {};
  for (const [name, value] of Object.entries(style)) {
    if (value === null || value === undefined || value === false) continue;
    const text = typeof value === "number" && value !== 0 && !UNITLESS.has(name) && !name.startsWith("--") ? `${value}px` : `${value}`;
    const key = kebab(name);
    verify(tag, key, text);
    made[key] = text;
  }
  return made;
}

function verify(tag, key, text) {
  const known = `${key}:${text}`;
  if (!checked.has(known)) {
    if (checked.size > 5000) checked.clear();
    checked.set(known, css(key, text));
  }
  const problem = checked.get(known);
  if (problem) throw new Error(`<${tag}> ${problem}`);
}

function painted(type, name, value) {
  const text = (name === "fontSize" || name === "letterSpacing") && !Number.isNaN(Number(value)) ? `${value}px` : `${value}`;
  verify(type, kebab(name), text);
  return text;
}

function element(type, props) {
  const shape = SHAPES.has(type);
  if (!shape && !TAGS.has(type)) throw new Error(`<${type}> is not supported; ${HINTS[type] ?? "use div, span or one of the elements in AUTHORING.md"}`);
  const made = {};
  if (type === "input" && props?.type && !INPUTS.has(props.type)) {
    throw new Error(`<input type="${props.type}"> is not supported; use one of ${[...INPUTS].join(", ")}, or the DateField component`);
  }
  for (const [name, value] of Object.entries(props ?? {})) {
    if (value === undefined || value === null || name === "children") continue;
    const fine = COMMON.has(name) || EVENTS.has(name) || name.startsWith("aria-") || name.startsWith("data-")
      || (shape ? SHAPE.has(name) : PROPS[type]?.has(name));
    if (!fine) throw new Error(`<${type}> has no prop ${name}; ${PROP_HINTS[name] ?? "use className and a stylesheet for its look"}`);
    if (name === "ref") made.ref = referring(type, value);
    else if (name === "style") made.style = inline(type, value);
    else if (name === "className") made.className = Array.isArray(value) ? value.filter(Boolean).join(" ") : value === false ? "" : `${value}`;
    else if (shape && PAINT.has(name)) made[name] = painted(type, name, value);
    else if (value !== false || name.startsWith("aria-")) made[name] = value;
  }
  return made;
}

function referring(type, ref) {
  if (KIT.has(type) || (SHAPES.has(type) && type !== "svg")) {
    throw new Error(`<${type}> takes no ref; put the ref on ${KIT.has(type) ? "a <div> around it" : "the <svg>"}`);
  }
  if (typeof ref !== "function" && !(typeof ref === "object" && "current" in ref)) throw new Error(`<${type}> ref takes useRef(null) or a function`);
  return ref;
}

export function h(type, props, ...children) {
  if (typeof type !== "string") return { type, props: props ?? {}, children };
  if (!KIT.has(type)) return { type, props: element(type, props), children };
  if (props?.ref) referring(type, props.ref);
  if (!props || !("className" in props || "style" in props)) return { type, props: props ?? {}, children };
  const { className, style, ...rest } = props;
  if (className) rest.className = `${className}`;
  if (style) rest.style = inline(type, style);
  return { type, props: rest, children };
}

