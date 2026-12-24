const HEARD = { keydown: "onKeyDown", keyup: "onKeyUp", resize: "resize", scroll: "scroll" };
const page = { width: 800, height: 600, ratio: 1, x: 0, y: 0, wide: 0, tall: 0 };
let guess = "unread";

function measuredPage() {
  if (guess === "unread") guess = "read";
  return page;
}

function listeners(type) {
  if (view === null) throw new Error("window hears events in the view: call addEventListener in useEffect; app.ts has none");
  if (!Object.hasOwn(HEARD, type)) throw new Error(`window hears keydown, keyup, resize and scroll, not ${type}; use a prop such as onClick on an element`);
  return HEARD[type];
}

const captures = (options) => Boolean(typeof options === "object" ? options?.capture : options);
const heldAs = (list, run, options) => list?.find((held) => held.run === run && held.capture === captures(options));

function hear(store, on, run, options) {
  callable("addEventListener", run);
  const list = store.get(on) ?? [];
  if (heldAs(list, run, options)) return;
  if (list.length >= MOST) throw new Error(`addEventListener takes at most ${MOST} listeners of one kind; remove those it no longer needs`);
  store.set(on, [...list, { run, capture: captures(options), once: Boolean(options?.once), passive: Boolean(options?.passive) }]);
}

const unheard = (store, on, gone) => void store.set(on, store.get(on).filter((held) => held !== gone));

function ring(store, on, event, capture) {
  for (const held of store.get(on) ?? []) {
    if (held.capture !== capture || !store.get(on).includes(held)) continue;
    if (held.once) unheard(store, on, held);
    if (event instanceof AppEvent) AppEvent.hand(event, held);
    else held.run(event);
    if (event instanceof AppEvent && AppEvent.halted(event)) return;
  }
}

const aired = (on, event, capture = false) => ring(view.window, on, event, capture);

const windowEvent = (type) => ({ type, target: globalThis.window, currentTarget: globalThis.window, defaultPrevented: false, preventDefault() {}, stopPropagation() {} });

function seen(next) {
  const [sized, scrolled] = [["width", "height", "ratio"], ["x", "y"]].map((names) => names.some((name) => next[name] !== undefined && next[name] !== page[name]));
  Object.assign(page, next);
  const wrong = sized && guess === "read";
  if (next.width !== undefined) guess = "known";
  if (wrong) return true;
  if (sized) aired("resize", windowEvent("resize"));
  if (scrolled) aired("scroll", windowEvent("scroll"));
}

const WINDOW = {
  addEventListener(type, run, options) {
    const on = listeners(type);
    hear(view.window, on, run, options);
  },
  removeEventListener(type, run, options) {
    if (view === null || !Object.hasOwn(HEARD, type)) return;
    const held = heldAs(view.window.get(HEARD[type]), run, options);
    if (held) unheard(view.window, HEARD[type], held);
  },
  get innerWidth() { return Math.round(measuredPage().width); },
  get innerHeight() { return Math.round(measuredPage().height); },
  get devicePixelRatio() { return measuredPage().ratio; },
  get scrollX() { return page.x; },
  get scrollY() { return page.y; },
};

for (const name of ["devicePixelRatio", "innerWidth", "innerHeight", "scrollX", "scrollY"]) {
  Object.defineProperty(globalThis, name, { get: () => WINDOW[name], configurable: true });
}
Object.defineProperty(globalThis, "window", {
  configurable: true, writable: true,
  value: new Proxy(WINDOW, {
    get(held, name) {
      if (name === "window" || name === "self") return globalThis.window;
      if (name in held || typeof name === "symbol") return held[name];
      if (name in globalThis && !`${name}`.startsWith("__")) return globalThis[name];
      throw new ReferenceError(`${name} is not defined`);
    },
    set(_, name) { throw new Error(`Apps set nothing on window; keep ${String(name)} in a module or in useRef`); },
  }),
});

const only = (name, held, hint, hints = {}) => {
  const way = (key) => Object.hasOwn(hints, key) ? hints[key] : hint;
  return new Proxy(held, {
    get(_, key) {
      if (key in held || typeof key === "symbol") return held[key];
      throw new Error(`${name} has no ${key}; ${way(key)}`);
    },
    set(_, key) { throw new Error(`Apps set no ${String(key)} on ${name}; ${way(key)}`); },
  });
};
const REF = "put a ref on the element; ref.current measures with getBoundingClientRect(), scrolls and takes the focus";
const PAGE = only("document.documentElement", {
  get clientWidth() { return WINDOW.innerWidth; },
  get clientHeight() { return WINDOW.innerHeight; },
  get scrollLeft() { return page.x; },
  get scrollTop() { return page.y; },
  get scrollWidth() { return Math.max(WINDOW.innerWidth, Math.round(page.wide)); },
  get scrollHeight() { return Math.max(WINDOW.innerHeight, Math.round(page.tall)); },
}, "it only says how large the page is and how far it is scrolled; for elements use a ref", {
  style: "put a ref on your outermost element and set ref.current.style, or write the variable in its prop style",
  classList: "keep the class in state and write it in the className of your outermost element", dataset: "write data- attributes on your outermost element",
});
globalThis.document = only("the document of an App", {
  documentElement: PAGE,
  getElementById(id) {
    if (!FINDS.ids) throw new Error("Liquid finds elements by id only when the App writes getElementById out; write document.getElementById(id)");
    const at = shownNodes().find((node) => node.props.id !== undefined && `${node.props.id}` === `${id}`);
    return at && id !== "" ? handle(at) : null;
  },
  querySelector(selector) { return found(selector).map(handle)[0] ?? null; },
  querySelectorAll(selector) { return found(selector).map(handle); },
  createElement(tag) {
    if (`${tag}`.toLowerCase() !== "canvas") throw new Error(`document.createElement makes only a "canvas" to draw on out of sight; render a <${tag}> in the view`);
    return hiddenCanvas();
  },
  addEventListener: WINDOW.addEventListener, removeEventListener: WINDOW.removeEventListener,
}, "use state, className and ref", {
  getElementsByClassName: REF, getElementsByTagName: REF,
  createElementNS: "render the element, for example <svg>", createTextNode: "render the text",
  body: "style body in a .css file; for elements use a ref", head: "import a .css file in ui.tsx",
  title: "a person names the App; show a heading in the view", cookie: "keep data in a table of the App", location: "Apps have no address; keep the open part in state",
  activeElement: "keep it in state with onFocus and onBlur", execCommand: "people copy the text they selected", fonts: "put the font in the App's files and name it in @font-face",
});
