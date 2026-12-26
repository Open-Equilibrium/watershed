export interface Field { kind: string; options?: string[]; formula?: string; table?: string; several?: boolean }
export interface AppTable { name: string; fields: Record<string, Field> }
export interface Row { id: string; fields: Record<string, unknown> }
export interface TableRef {
  get(id: string): Row | null;
  list(options?: { filter?: Record<string, unknown>; sort?: { field: string; desc?: boolean }; start?: number; limit?: number }): Row[];
  insert(values: Record<string, unknown>): string;
  update(id: string, values: Record<string, unknown>): void;
  remove(id: string): void;
}
export interface Database { table(ref: AppTable | string): TableRef }
export declare function text(): Field;
export declare function number(): Field;
export declare function date(): Field;
export declare function checkbox(): Field;
export declare function file(): Field;
export declare function button(): Field;
export declare function select(options: string[], holds?: { several?: boolean }): Field;
export declare function formula(expression: string): Field;
export declare function link(target: AppTable, holds?: { several?: boolean }): Field;
export declare function connection(): { kind: "connection" };
export declare function table(name: string, fields: Record<string, Field>): AppTable;
export declare function query<A = Record<string, unknown>, R = unknown>(fn: (db: Database, args: A) => R): unknown;
export declare function action<A = Record<string, unknown>, R = unknown>(spec: { description: string; args?: Record<string, Field> }, fn: (db: Database, args: A) => R): unknown;
export declare function app(spec: { tables?: Record<string, AppTable>; connections?: Record<string, { kind: "connection" }>; queries?: Record<string, unknown>; actions?: Record<string, unknown> }): unknown;

export type Child = Element | string | number | boolean | null | undefined | Child[];
export interface Element { type: unknown; props: Record<string, unknown>; children: Child[] }
export type Component<P = {}> = (props: P) => Child;
export declare const Fragment: Component<{ key?: string | number; children?: Child }>;

export declare function useState<T>(initial: T | (() => T)): [T, (next: T | ((previous: T) => T)) => void];
export declare function useQuery<T = unknown>(name: string, args?: Record<string, unknown>): T | undefined;
export declare function useAction<A = Record<string, unknown>, R = unknown>(name: string): (args?: A) => Promise<R>;
export interface RefObject<T> { current: T }
export type Ref<T> = RefObject<T | null> | ((value: T | null) => void | (() => void)) | null;
export declare function useRef<T>(initial: T | null): RefObject<T | null>;
export declare function useRef<T>(initial: T): RefObject<T>;
export declare function useMemo<T>(make: () => T, deps?: unknown[]): T;
export declare function useCallback<T extends (...args: any[]) => unknown>(run: T, deps?: unknown[]): T;
export declare function useEffect(run: () => void | (() => void), deps?: unknown[]): void;
export declare function useLayoutEffect(run: () => void | (() => void), deps?: unknown[]): void;
export declare function useReducer<S, A = void>(reduce: (state: S, action: A) => S, start: S): [S, (action: A) => void];
export declare function useReducer<S, I, A = void>(reduce: (state: S, action: A) => S, start: I, begin: (start: I) => S): [S, (action: A) => void];
export declare function useId(): string;
export interface Context<T> extends Component<{ value: T; children?: Child }> { Provider: Component<{ value: T; children?: Child }>; Consumer: Component<{ children: (value: T) => Child }> }
export declare function createContext<T>(fallback: T): Context<T>;
export declare function useContext<T>(context: Context<T>): T;
export declare function use<T>(context: Context<T>): T;
export declare function useImperativeHandle<T>(ref: Ref<T> | undefined, make: () => T, deps?: unknown[]): void;
export declare function forwardRef<T, P = {}>(render: (props: P, ref: Ref<T>) => Child): Component<P & { ref?: Ref<T> }>;
export declare function memo<P>(component: Component<P>): Component<P>;
export declare function useInterval(run: (() => void | Promise<void>) | null, ms: number | null): void;

export interface AppRect { x: number; y: number; width: number; height: number; left: number; top: number; right: number; bottom: number }
export interface ScrollTo { left?: number; top?: number; behavior?: "auto" | "instant" | "smooth" }
type Edge = "start" | "center" | "end" | "nearest";
export type AppValidity = Record<"valid" | "valueMissing" | "typeMismatch" | "patternMismatch" | "tooLong" | "tooShort" | "rangeUnderflow" | "rangeOverflow" | "stepMismatch" | "badInput" | "customError", boolean>;
export interface AppFileList { readonly length: number; readonly [at: number]: File; item(at: number): File | null; [Symbol.iterator](): IterableIterator<File> }
export type AppStyle = Record<string, string> & { getPropertyValue(name: string): string; setProperty(name: string, value: string): void; removeProperty(name: string): string };
export interface AppElement {
  readonly textContent: string; readonly innerText: string; readonly tagName: string; readonly id: string; readonly className: string; readonly name: string; readonly type: string;
  readonly dataset: Record<string, string>; readonly disabled: boolean; readonly style: AppStyle;
  readonly parentElement: AppElement | null;
  readonly offsetLeft: number; readonly offsetTop: number; readonly offsetWidth: number; readonly offsetHeight: number;
  readonly clientLeft: number; readonly clientTop: number; readonly clientWidth: number; readonly clientHeight: number;
  readonly scrollWidth: number; readonly scrollHeight: number; scrollLeft: number; scrollTop: number;
  getAttribute(name: string): string | null; matches(selector: string): boolean; closest(selector: string): AppElement | null;
  querySelector(selector: string): AppElement | null; querySelectorAll(selector: string): AppElement[]; contains(other: AppElement | null): boolean; getBoundingClientRect(): AppRect;
  scrollTo(to: ScrollTo): void; scrollTo(left: number, top: number): void; scrollBy(by: ScrollTo): void; scrollBy(left: number, top: number): void;
  scrollIntoView(how?: boolean | { block?: Edge; inline?: Edge; behavior?: "auto" | "instant" | "smooth" }): void;
  value: string; checked: boolean; indeterminate: boolean; valueAsNumber: number; readonly valueAsDate: Date | null; readonly defaultValue: string;
  selectionStart: number | null; selectionEnd: number | null; select(): void; setSelectionRange(start: number, end: number): void;
  readonly options: AppElement[]; readonly selectedOptions: AppElement[]; selectedIndex: number; readonly selected: boolean; readonly text: string;
  readonly form: AppElement | null; readonly elements: AppElement[] & Record<string, AppElement>; readonly required: boolean;
  readonly willValidate: boolean; readonly validity: AppValidity; readonly validationMessage: string;
  readonly files: AppFileList | null; checkValidity(): boolean; reportValidity(): boolean; setCustomValidity(message: string): void;
  stepUp(count?: number): void; stepDown(count?: number): void; showPicker(): void; reset(): void; requestSubmit(button?: AppElement): void;
  open: boolean; returnValue: string; show(): void; showModal(): void; close(returnValue?: string): void;
  width: number; height: number; getContext(kind: "2d"): CanvasRenderingContext2D;
  addEventListener(type: AppEventName, run: Listener, options?: boolean | { capture?: boolean; once?: boolean; passive?: boolean }): void;
  removeEventListener(type: AppEventName, run: Listener, options?: boolean | { capture?: boolean }): void;
  click(): void; focus(): void; blur(): void; setPointerCapture(pointerId?: number): void; releasePointerCapture(pointerId?: number): void;
}
export interface AppEvent {
  readonly type: string; readonly target: AppElement; readonly currentTarget: AppElement; readonly defaultPrevented: boolean;
  x: number; y: number; width: number; height: number; clientX: number; clientY: number;
  pointerId: number; pointerType: "mouse" | "touch" | "pen"; button: number; buttons: number; deltaX: number; deltaY: number;
  key: string; code: string; repeat: boolean; shiftKey: boolean; metaKey: boolean; ctrlKey: boolean; altKey: boolean;
  readonly propertyName: string; readonly animationName: string; readonly elapsedTime: number;
  submitter: AppElement | null; oldState: "open" | "closed"; newState: "open" | "closed";
  readonly clipboardData: { readonly types: string[]; getData(type: "text/plain" | "text"): string };
  preventDefault(): void; stopPropagation(): void; stopImmediatePropagation(): void;
}
export type AppEventName = "click" | "dblclick" | "pointerdown" | "pointermove" | "pointerup" | "pointercancel" | "pointerenter" | "pointerleave"
  | "mousedown" | "mousemove" | "mouseup" | "mouseenter" | "mouseleave" | "keydown" | "keyup" | "input" | "change" | "select" | "paste" | "focus" | "blur" | "wheel" | "scroll"
  | "submit" | "reset" | "invalid" | "toggle" | "close" | "cancel" | "transitionend" | "animationstart" | "animationiteration" | "animationend";
type Listener = (event: AppEvent) => void | Promise<void>;

type WindowListen = {
  (type: "keydown" | "keyup", run: (event: AppEvent) => void, options?: boolean | { capture?: boolean; once?: boolean }): void;
  (type: "resize" | "scroll", run: () => void, options?: boolean | { capture?: boolean; once?: boolean; passive?: boolean }): void;
};
export interface AppWindow {
  addEventListener: WindowListen; removeEventListener: WindowListen;
  readonly innerWidth: number; readonly innerHeight: number; readonly devicePixelRatio: number; readonly scrollX: number; readonly scrollY: number;
}

export interface Frame { time: number; dt: number; width: number; height: number; reduced: boolean; dark: boolean; style: { getPropertyValue(name: string): string } }

export interface Markup {
  dir?: "ltr" | "rtl" | "auto"; className?: string; style?: Record<string, string | number>; id?: string; title?: string; role?: string; tabIndex?: number; key?: string | number;
  ref?: Ref<AppElement>; autoFocus?: boolean; children?: Child;
  onClick?: Listener; onDoubleClick?: Listener; onContextMenu?: Listener; onPointerDown?: Listener; onPointerMove?: Listener; onPointerUp?: Listener; onPointerCancel?: Listener;
  onPointerEnter?: Listener; onPointerLeave?: Listener; onKeyDown?: Listener; onKeyUp?: Listener; onChange?: Listener; onInput?: Listener; onSelect?: Listener; onPaste?: Listener;
  onMouseDown?: Listener; onMouseMove?: Listener; onMouseUp?: Listener; onMouseEnter?: Listener; onMouseLeave?: Listener; onScroll?: Listener;
  onTransitionEnd?: Listener; onAnimationStart?: Listener; onAnimationIteration?: Listener; onAnimationEnd?: Listener;
  onFocus?: Listener; onBlur?: Listener; onWheel?: Listener; onSubmit?: Listener;
  onReset?: Listener; onInvalid?: Listener; onToggle?: Listener; onClose?: Listener; onCancel?: Listener;
  draw?: (context: CanvasRenderingContext2D, frame: Frame) => void; animate?: boolean;
  [attribute: string]: unknown;
}
declare global {
  function setTimeout(run: (...args: any[]) => void, ms?: number, ...args: unknown[]): number;
  function setInterval(run: (...args: any[]) => void, ms: number, ...args: unknown[]): number;
  function clearTimeout(id?: number | null): void;
  function clearInterval(id?: number | null): void;
  function requestAnimationFrame(run: (time: number) => void): number;
  function cancelAnimationFrame(id?: number | null): void;
  function getComputedStyle(canvas: AppElement): { getPropertyValue(name: `--${string}`): string };
  const performance: { now(): number };
  const window: AppWindow;
  const document: Pick<AppWindow, "addEventListener" | "removeEventListener"> & {
    readonly documentElement: Readonly<Pick<AppElement, "clientWidth" | "clientHeight" | "scrollLeft" | "scrollTop" | "scrollWidth" | "scrollHeight">>;
    getElementById(id: string): AppElement | null; querySelector(selector: string): AppElement | null; querySelectorAll(selector: string): AppElement[];
    createElement(tag: "canvas"): AppElement;
  };
  class ImageData {
    constructor(width: number, height: number);
    constructor(data: Uint8ClampedArray, width: number, height?: number);
    readonly width: number; readonly height: number; readonly data: Uint8ClampedArray;
  }
  const devicePixelRatio: number, innerWidth: number, innerHeight: number, scrollX: number, scrollY: number;
  class File {
    private constructor();
    readonly name: string; readonly size: number; readonly type: string; readonly lastModified: number;
    text(): Promise<string>; arrayBuffer(): Promise<ArrayBuffer>; bytes(): Promise<Uint8Array>;
  }
  interface CanvasGradient { addColorStop(at: number, colour: string): void }
  interface CanvasRenderingContext2D {
    readonly canvas: AppElement | null; width: number; height: number; fillStyle: string | CanvasGradient; strokeStyle: string | CanvasGradient; lineWidth: number; globalAlpha: number;
    font: string; textAlign: "start" | "end" | "left" | "right" | "center"; textBaseline: "alphabetic" | "top" | "middle" | "bottom" | "hanging" | "ideographic";
    lineCap: "butt" | "round" | "square"; lineJoin: "miter" | "round" | "bevel"; shadowBlur: number; shadowColor: string; globalCompositeOperation: string; imageSmoothingEnabled: boolean;
    reset(): void; save(): void; restore(): void; beginPath(): void; closePath(): void;
    stroke(path?: Path2D): void; fill(rule?: "nonzero" | "evenodd"): void; fill(path: Path2D, rule?: "nonzero" | "evenodd"): void; clip(rule?: "nonzero" | "evenodd"): void; clip(path: Path2D, rule?: "nonzero" | "evenodd"): void;
    fillRect(x: number, y: number, w: number, h: number): void; strokeRect(x: number, y: number, w: number, h: number): void; clearRect(x: number, y: number, w: number, h: number): void;
    rect(x: number, y: number, w: number, h: number): void; roundRect(x: number, y: number, w: number, h: number, r?: number | number[]): void;
    moveTo(x: number, y: number): void; lineTo(x: number, y: number): void; quadraticCurveTo(cx: number, cy: number, x: number, y: number): void;
    bezierCurveTo(ax: number, ay: number, bx: number, by: number, x: number, y: number): void; arc(x: number, y: number, r: number, from: number, to: number, back?: boolean): void;
    ellipse(x: number, y: number, rx: number, ry: number, turn: number, from: number, to: number, back?: boolean): void; setLineDash(dashes: number[]): void;
    fillText(text: string, x: number, y: number): void; strokeText(text: string, x: number, y: number): void; drawImage(image: AppElement | string, x: number, y: number, w?: number, h?: number): void;
    translate(x: number, y: number): void; rotate(angle: number): void; scale(x: number, y: number): void; setTransform(a: number, b: number, c: number, d: number, e: number, f: number): void; resetTransform(): void;
    createLinearGradient(x0: number, y0: number, x1: number, y1: number): CanvasGradient; createRadialGradient(x0: number, y0: number, r0: number, x1: number, y1: number, r1: number): CanvasGradient;
  }
  interface Path2D extends Pick<CanvasRenderingContext2D, "closePath" | "rect" | "roundRect" | "moveTo" | "lineTo" | "quadraticCurveTo" | "bezierCurveTo" | "arc" | "ellipse"> { addPath(path: Path2D): void }
  const Path2D: { new (path?: Path2D | string): Path2D };
  class FormData {
    constructor(form?: AppElement, submitter?: AppElement | null);
    append(name: string, value: string | File): void; delete(name: string): void; get(name: string): string | File | null; getAll(name: string): (string | File)[];
    has(name: string): boolean; set(name: string, value: string | File): void; forEach(run: (value: string | File, name: string) => void): void;
    entries(): IterableIterator<[string, string | File]>; keys(): IterableIterator<string>; values(): IterableIterator<string | File>; [Symbol.iterator](): IterableIterator<[string, string | File]>;
  }
  class ResizeObserver {
    constructor(run: (entries: { target: AppElement; contentRect: AppRect; contentBoxSize: { inlineSize: number; blockSize: number }[]; borderBoxSize: { inlineSize: number; blockSize: number }[] }[], observer: ResizeObserver) => void);
    observe(element: AppElement): void; unobserve(element: AppElement): void; disconnect(): void;
  }
  class IntersectionObserver {
    constructor(run: (entries: { target: AppElement; isIntersecting: boolean; intersectionRatio: number; boundingClientRect: AppRect; intersectionRect: AppRect }[], observer: IntersectionObserver) => void, options?: { root?: AppElement | null; rootMargin?: string; threshold?: number | number[] });
    observe(element: AppElement): void; unobserve(element: AppElement): void; disconnect(): void;
  }
  namespace JSX {
    type Element = import("liquid:app").Element;
    type ElementType = string | ((props: any) => Child);
    interface ElementChildrenAttribute { children: unknown }
    interface IntrinsicAttributes { key?: string | number }
    interface IntrinsicElements { [element: string]: Markup }
  }
}
