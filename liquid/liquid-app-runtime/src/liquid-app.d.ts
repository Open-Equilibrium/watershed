export interface Field { kind: string; options?: string[]; formula?: string; table?: string }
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
export declare function select(options: string[]): Field;
export declare function formula(expression: string): Field;
export declare function link(target: AppTable): Field;
export declare function connection(): { kind: "connection" };
export declare function table(name: string, fields: Record<string, Field>): AppTable;
export declare function query<A = Record<string, unknown>, R = unknown>(fn: (db: Database, args: A) => R): unknown;
export declare function action<A = Record<string, unknown>, R = unknown>(spec: { description: string; args?: Record<string, Field> }, fn: (db: Database, args: A) => R): unknown;
export declare function app(spec: { tables?: Record<string, AppTable>; connections?: Record<string, { kind: "connection" }>; queries?: Record<string, unknown>; actions?: Record<string, unknown> }): unknown;

export type Child = Element | string | number | boolean | null | undefined | Child[];
export interface Element { type: unknown; props: Record<string, unknown>; children: Child[] }

export type ColorToken = "text" | "textMuted" | "accent" | "success" | "warning" | "danger" | "data1" | "data2" | "data3";

interface Labelled { label?: string }
interface Coloured { color?: ColorToken }
interface Painted { fill?: ColorToken; stroke?: ColorToken }
interface Stroked { stroke?: ColorToken }
interface Layout { children?: Child }

export declare function Stack(props: Layout & { gap?: number }): Element;
export declare function Row(props: Layout & { gap?: number }): Element;
export declare function Card(props: Layout): Element;
export declare function Heading(props: Layout): Element;
export declare function Text(props: Layout & Coloured): Element;
export declare function Button(props: Layout & Labelled & { onPress?: () => void | Promise<void> }): Element;
export declare function TextField(props: Labelled & { value: string; onChange?: (value: string) => void }): Element;
export declare function NumberField(props: Labelled & { value: number; onChange?: (value: number) => void }): Element;
export declare function DateField(props: Labelled & { value: string; onChange?: (value: string) => void }): Element;
export declare function Select(props: Labelled & { options: string[]; value: string; onChange?: (value: string) => void }): Element;
export declare function Checkbox(props: Labelled & { checked: boolean; onChange?: (checked: boolean) => void }): Element;
export declare function Segments(props: { options: string[]; value: string; onChange?: (value: string) => void }): Element;
export declare function Table(props: {
  columns: string[];
  rows: (string | number | boolean | null)[][];
  onRowPress?: (index: number) => void;
}): Element;
export declare function Drawing(props: { width: number; height: number; children?: Child }): Element;
export declare function Rect(props: Labelled & Painted & { x: number; y: number; width: number; height: number; onPress?: () => void }): Element;
export declare function Circle(props: Labelled & Painted & { cx: number; cy: number; r: number; onPress?: () => void }): Element;
export declare function Line(props: Labelled & Stroked & { x1: number; y1: number; x2: number; y2: number; onPress?: () => void }): Element;
export declare function Path(props: Labelled & Painted & { d: string; onPress?: () => void }): Element;
export declare function Label(props: Labelled & Coloured & { x: number; y: number; text: string; onPress?: () => void }): Element;

export declare function useState<T>(initial: T | (() => T)): [T, (next: T | ((previous: T) => T)) => void];
export declare function useQuery<T = unknown>(name: string, args?: Record<string, unknown>): T | undefined;
export declare function useAction<A = Record<string, unknown>, R = unknown>(name: string): (args?: A) => Promise<R>;
export declare function useRef<T>(initial: T): { current: T };
export declare function useMemo<T>(make: () => T, deps: unknown[]): T;
export declare function useEffect(run: () => void | (() => void), deps: unknown[]): void;
export declare function useInterval(run: () => void | Promise<void>, ms: number | null): void;

export interface AppEvent {
  type: string;
  target: { value?: string; checked?: boolean };
  x: number; y: number; width: number; height: number; key: string; repeat: boolean; deltaY: number;
  shiftKey: boolean; metaKey: boolean; ctrlKey: boolean; altKey: boolean;
  preventDefault(): void; stopPropagation(): void;
}
type Listener = (event: AppEvent) => void | Promise<void>;

export interface Frame { time: number; dt: number; width: number; height: number; reduced: boolean }

export interface Markup {
  className?: string; style?: Record<string, string | number>; id?: string; title?: string; role?: string; tabIndex?: number; key?: string | number;
  children?: Child;
  onClick?: Listener; onDoubleClick?: Listener; onPointerDown?: Listener; onPointerMove?: Listener; onPointerUp?: Listener;
  onPointerEnter?: Listener; onPointerLeave?: Listener; onKeyDown?: Listener; onKeyUp?: Listener; onChange?: Listener; onInput?: Listener;
  onFocus?: Listener; onBlur?: Listener; onWheel?: Listener;
  draw?: (context: CanvasRenderingContext2D, frame: Frame) => void; animate?: boolean;
  [attribute: string]: unknown;
}
declare global { namespace JSX { interface IntrinsicElements { [element: string]: Markup } } }
