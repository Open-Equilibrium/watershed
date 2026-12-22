const HEARD = { keydown: "onKeyDown", keyup: "onKeyUp", resize: "resize", scroll: "scroll" };
const page = { width: 800, height: 600, ratio: 1, x: 0, y: 0 };
let guess = "unread";

function measuredPage() {
  if (guess === "unread") guess = "read";
  return page;
}

function listeners(type) {
  if (view === null) throw new Error("window hears events in the view: call addEventListener in useEffect; app.ts has none");
  if (!Object.hasOwn(HEARD, type)) throw new Error(`window hears keydown, keyup, resize and scroll, not ${type}; use a prop such as onClick on an element`);
  const on = HEARD[type];
  if (!view.window.has(on)) view.window.set(on, []);
  return view.window.get(on);
}

const sameListener = (run, capture) => (held) => held.run === run && held.capture === capture;
const captures = (options) => Boolean(typeof options === "object" ? options?.capture : options);

function aired(on, event, capture = false) {
  for (const held of [...(view.window.get(on) ?? [])]) {
    if (held.capture !== capture) continue;
    if (held.once) unheard(on, held);
    held.run(event);
  }
}

function unheard(on, held) {
  const list = view.window.get(on);
  const at = list?.indexOf(held) ?? -1;
  if (at >= 0) list.splice(at, 1);
}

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
    const [list, capture] = [listeners(type), captures(options)];
    callable("addEventListener", run);
    if (list.some(sameListener(run, capture))) return;
    if (list.length >= MOST) throw new Error(`window hears at most ${MOST} listeners of one kind; remove those it no longer needs`);
    list.push({ run, capture, once: Boolean(options?.once) });
  },
  removeEventListener(type, run, options) {
    if (view === null || !Object.hasOwn(HEARD, type)) return;
    const held = listeners(type).find(sameListener(run, captures(options)));
    if (held) unheard(HEARD[type], held);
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
