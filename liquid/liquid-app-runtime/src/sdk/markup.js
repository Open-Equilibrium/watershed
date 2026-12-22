const css = globalThis.__liquid_css;

export const Stack = "Stack", Row = "Row", Card = "Card", Heading = "Heading", Text = "Text", Button = "Button";
export const TextField = "TextField", NumberField = "NumberField", DateField = "DateField", Select = "Select";
export const Checkbox = "Checkbox", Segments = "Segments", Table = "Table", Drawing = "Drawing", Rect = "Rect";
export const Circle = "Circle", Line = "Line", Path = "Path", Label = "Label";
const KIT = new Set([Stack, Row, Card, Heading, Text, Button, TextField, NumberField, DateField, Select, Checkbox,
  Segments, Table, Drawing, Rect, Circle, Line, Path, Label]);

export const Fragment = Symbol.for("liquid.fragment");

const words = (text) => new Set(text.split(" "));
const SHAPES = words("svg g path rect circle ellipse line polyline polygon text tspan textPath title desc symbol use clipPath mask defs linearGradient radialGradient stop marker pattern filter feGaussianBlur feOffset feDropShadow feFlood feMerge feMergeNode feComposite feBlend feColorMatrix feMorphology feComponentTransfer feFuncR feFuncG feFuncB feFuncA");
const TAGS = words("div span a p h1 h2 h3 h4 h5 h6 hgroup ul ol menu li dl dt dd button input textarea select option optgroup datalist label legend output img br wbr hr strong b em i u s big del ins small sub sup code pre kbd samp var dfn abbr cite q data mark bdi blockquote section article search header footer main nav aside form figure figcaption fieldset address canvas progress meter time table caption colgroup col thead tbody tfoot tr td th details summary dialog");
const HINTS = {
  style: "put CSS in a .css file and import it", link: "import \"./styles.css\" in ui.tsx", script: "import the file in ui.tsx",
  iframe: "Apps cannot show web pages", video: "video is not supported yet; animate with @keyframes or <canvas>",
  audio: "sound is not supported yet", ruby: "write the reading as text beside the word", bdo: "use <bdi> or the dir attribute",
  picture: "use <img>", map: "use an <svg> with onClick on its shapes", noscript: "Apps always run", template: "write a component",
  slot: "write a component with children", feTurbulence: "put a picture with the noise in the App's files", feImage: "draw the picture as a shape under this one",
  feTile: "use <pattern>", feDisplacementMap: "draw the bent shape as a <path>",
  feDiffuseLighting: "use a gradient or <feDropShadow>", feSpecularLighting: "use a gradient or <feDropShadow>", feConvolveMatrix: "use <feGaussianBlur> or <feMorphology>",
};
const COMMON = words("ref className style id title role tabIndex key hidden autoFocus lang dir translate spellCheck autoCapitalize autoCorrect inputMode enterKeyHint suppressHydrationWarning contentEditable suppressContentEditableWarning");
const EVENTS = words("onClick onDoubleClick onPointerDown onPointerMove onPointerUp onPointerCancel onPointerEnter onPointerLeave onKeyDown onKeyUp onChange onInput onFocus onBlur onWheel onSubmit onMouseDown onMouseMove onMouseUp onMouseEnter onMouseLeave onScroll onTransitionEnd onAnimationStart onAnimationIteration onAnimationEnd onReset onInvalid onToggle onClose onCancel");
const SENDS = "type name value disabled form formAction formNoValidate";
const PROPS = {
  a: words("href target rel hrefLang type name"), img: words("src alt width height"), canvas: words("width height draw animate"), label: words("htmlFor"), time: words("dateTime"),
  input: words(`${SENDS} checked defaultValue defaultChecked placeholder min max step pattern required readOnly multiple minLength maxLength size list autoComplete accept`),
  textarea: words("value defaultValue placeholder rows cols wrap name disabled required readOnly minLength maxLength form autoComplete"),
  select: words("value defaultValue name disabled required multiple size form autoComplete"),
  option: words("value disabled label"), optgroup: words("label disabled"), button: words(SENDS), output: words("name form htmlFor"),
  form: words("name method action noValidate autoComplete"), fieldset: words("name disabled form"),
  progress: words("value max"), meter: words("value max min low high optimum"), ol: words("start type reversed"), li: words("value"),
  details: words("open name"), dialog: words("open"), data: words("value"), del: words("cite dateTime"), ins: words("cite dateTime"),
  q: words("cite"), blockquote: words("cite"), td: words("colSpan rowSpan headers"), th: words("colSpan rowSpan headers scope abbr"),
  col: words("span"), colgroup: words("span"),
};
const SHAPE = words("d x y x1 y1 x2 y2 cx cy r rx ry width height viewBox preserveAspectRatio points transform fill stroke strokeWidth strokeLinecap strokeLinejoin strokeDasharray strokeDashoffset strokeMiterlimit fillOpacity strokeOpacity fillRule clipRule opacity textAnchor dominantBaseline fontSize fontWeight fontFamily letterSpacing offset stopColor stopOpacity gradientUnits gradientTransform spreadMethod fx fy dx dy pathLength vectorEffect xmlns markerStart markerMid markerEnd markerWidth markerHeight markerUnits refX refY orient filter patternUnits patternContentUnits patternTransform filterUnits in in2 result stdDeviation floodColor floodOpacity type values operator radius mode colorInterpolationFilters shapeRendering paintOrder href startOffset clipPath clipPathUnits mask maskUnits maskContentUnits slope intercept tableValues amplitude exponent");
const SPACES = "userSpaceOnUse objectBoundingBox";
const MANNERS = {
  gradientUnits: SPACES, patternUnits: SPACES, patternContentUnits: SPACES, filterUnits: SPACES, clipPathUnits: SPACES, maskUnits: SPACES, maskContentUnits: SPACES, spreadMethod: "pad reflect repeat",
  vectorEffect: "none non-scaling-stroke", shapeRendering: "auto crispEdges optimizeSpeed geometricPrecision", colorInterpolationFilters: "auto sRGB linearRGB",
  mode: "normal multiply screen overlay darken lighten color-dodge color-burn hard-light soft-light difference exclusion hue saturation color luminosity",
};
const TRANSFERS = { type: "identity linear discrete table gamma" };
const OWN_MANNERS = {
  feComposite: { operator: "over in out atop xor lighter" }, feMorphology: { operator: "erode dilate" },
  feColorMatrix: { type: "matrix saturate hueRotate luminanceToAlpha" },
  feFuncR: TRANSFERS, feFuncG: TRANSFERS, feFuncB: TRANSFERS, feFuncA: TRANSFERS,
};
const MOST_LEVELS = 32;
const PROP_HINTS = {
  class: "use className", for: "use htmlFor", onclick: "use onClick", href: "put it on an <a>, or use onClick", download: "an App saves no files; show the text for people to copy",
  dangerouslySetInnerHTML: "write the elements as TSX", autofocus: "use autoFocus",
  onTouchStart: "use onPointerDown", onPress: "use onClick",
  onMouseOver: "use onPointerEnter or :hover", onMouseOut: "use onPointerLeave or :hover", onTouchMove: "use onPointerMove", onTouchEnd: "use onPointerUp",
  onKeyPress: "use onKeyDown", onBeforeInput: "use onChange and leave out what you refuse", defaultValue: "use value",
  selected: "use value or defaultValue on the <select>",
  target: "a form of an App sends nothing; use onSubmit", encType: "a form of an App sends nothing; use onSubmit", capture: "the field opens the file dialog of the Mac", webkitdirectory: "use multiple; an App gets files, not folders",
  popover: "use <dialog> with show() or showModal(), or draw it from state", popoverTarget: "open a <dialog> with show() in onClick",
  closedby: "in onClick of the <dialog>, call close() when event.target is event.currentTarget",
  onScrollEnd: "use onScroll",
};
const INPUTS = words("text number password search email url tel date time datetime-local month week color range checkbox radio submit reset button hidden file");
const INPUT_HINTS = {
  image: "use <button> with an <img> inside",
  datetime: "use datetime-local",
};
const WORDY = /^(aria|data)-/;
const KEPT = words("checked open");
const UNITLESS = words("opacity zIndex flex flexGrow flexShrink order fontWeight lineHeight lineClamp WebkitLineClamp gridRow gridColumn gridRowStart gridRowEnd gridColumnStart gridColumnEnd gridArea aspectRatio scale strokeWidth fillOpacity strokeOpacity stopOpacity floodOpacity animationIterationCount strokeDashoffset strokeDasharray");
const PAINT = words("fill stroke strokeWidth strokeLinecap strokeLinejoin strokeDasharray strokeDashoffset fillOpacity strokeOpacity fillRule opacity textAnchor fontSize fontWeight fontFamily stopColor stopOpacity markerStart markerMid markerEnd floodColor floodOpacity strokeMiterlimit clipRule vectorEffect dominantBaseline letterSpacing paintOrder shapeRendering filter clipPath mask");
const checked = new Map();
const [skips, MOST_SKIPS] = [[], 20];

const kebab = (name) => name.startsWith("--") ? name
  : name.replace(/[A-Z]/g, (letter) => "-" + letter.toLowerCase()).replace(/^(webkit|moz|ms)-/, "-$1-");

const brief = (text) => /url\(|["']/.test(text) ? text : text.replace(/(\d\.\d{6})\d+/g, "$1");

function inline(tag, style) {
  if (style === null || typeof style !== "object") throw new Error(`<${tag}> style is an object, for example style={{ color: "red" }}`);
  const made = {};
  for (const [name, value] of Object.entries(style)) {
    if (value === null || value === undefined || value === false) continue;
    const unit = typeof value === "number" && value !== 0 && !UNITLESS.has(name) && !name.startsWith("--") ? "px" : "";
    const text = brief(`${value}${unit}`);
    const key = kebab(name);
    if (verify(tag, key, text)) made[key] = text;
  }
  return made;
}

function verify(tag, key, text) {
  const known = `${key}:${text}`;
  if (!checked.has(known)) {
    if (checked.size > 5000) checked.clear();
    checked.set(known, css(key, text));
    const [skipped, note] = checked.get(known) ?? [];
    if (skipped && skips.length < MOST_SKIPS) skips.push(`<${tag}> ${note}`);
  }
  const [skipped, problem] = checked.get(known) ?? [];
  if (problem && !skipped) throw new Error(`<${tag}> ${problem}`);
  return !skipped;
}

function painted(type, name, value) {
  const text = (name === "fontSize" || name === "letterSpacing") && !Number.isNaN(Number(value)) ? `${value}px` : brief(`${value}`);
  return verify(type, kebab(name), text) ? text : undefined;
}

function drawn(type, name, value) {
  if (PAINT.has(name)) return painted(type, name, value);
  if (name === "href" && !/^#./.test(value)) throw new Error(`<${type} href="${value}"> is not supported; name an element of this App, for example href="#icon"`);
  if (name === "tableValues" && `${value}`.trim().split(/[\s,]+/).length > MOST_LEVELS) throw new Error(`<${type}> tableValues has at most ${MOST_LEVELS} numbers`);
  const choices = OWN_MANNERS[type]?.[name] ?? MANNERS[name];
  if (choices && !choices.split(" ").includes(`${value}`)) {
    const hint = value === "arithmetic" ? 'for an inner shadow use operator="out"; ' : "";
    throw new Error(`<${type}> ${name}="${value}" is not supported; ${hint}use ${choices.replaceAll(" ", ", ")}`);
  }
  return typeof value === "string" ? brief(value) : value;
}

function element(type, props) {
  const shape = SHAPES.has(type);
  if (!shape && !TAGS.has(type)) throw new Error(`<${type}> is not supported; ${HINTS[type] ?? "use div, span or one of the elements in AUTHORING.md"}`);
  const made = {};
  if (type === "input" && props?.type && !INPUTS.has(props.type)) {
    throw new Error(`<input type="${props.type}"> is not supported; ${INPUT_HINTS[props.type] ?? `use one of ${[...INPUTS].join(", ")}`}`);
  }
  if (type === "input" && props?.type === "file" && `${props.value ?? ""}` !== "") throw new Error('<input type="file"> takes no value but ""; only a person chooses files');
  if (type === "form" && props?.action !== undefined && typeof props.action !== "function") throw new Error("<form action> takes a function of its FormData; an App has no address to send to");
  for (const [name, value] of Object.entries(props ?? {})) {
    if (value === undefined || value === null || name === "children") continue;
    const fine = COMMON.has(name) || EVENTS.has(name) || name.startsWith("aria-") || name.startsWith("data-")
      || (shape ? SHAPE.has(name) : PROPS[type]?.has(name));
    if (!fine) throw new Error(`<${type}> has no prop ${name}; ${PROP_HINTS[name] ?? "use className and a stylesheet for its look"}`);
    if (name === "ref") made.ref = referring(type, value);
    else if (name === "style") made.style = inline(type, value);
    else if (name === "className") made.className = Array.isArray(value) ? value.filter(Boolean).join(" ") : value === false ? "" : `${value}`;
    else if (shape && value !== false && !WORDY.test(name) && !EVENTS.has(name)) {
      const kept = drawn(type, name, value);
      if (kept !== undefined) made[name] = kept;
    }
    else if (value !== false || KEPT.has(name) || WORDY.test(name)) made[name] = value;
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
  if (typeof type === "function") {
    const inner = children.length === 0 ? props?.children : children.length === 1 ? children[0] : children;
    return { type, props: { ...props, children: inner }, children: [] };
  }
  if (typeof type !== "string") return { type, props: props ?? {}, children };
  if (!KIT.has(type)) {
    const made = element(type, props);
    return { type, props: made, children: EDITS.has(made.contentEditable) ? editable(type, made, children) : children };
  }
  if (props?.ref) referring(type, props.ref);
  if (!props || !("className" in props || "style" in props)) return { type, props: props ?? {}, children };
  const { className, style, ...rest } = props;
  if (className) rest.className = `${className}`;
  if (style) rest.style = inline(type, style);
  return { type, props: rest, children };
}

