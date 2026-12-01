// Types for the App kit, `liquid:app`. Runtime values are plain JSON-serializable props; handlers are functions.

export type Child = Element | string | number | boolean | null | undefined | Child[];
export interface Element {
  type: unknown;
  props: Record<string, unknown>;
  children: Child[];
}

interface Labelled {
  label?: string;
}
interface Layout extends Labelled {
  children?: Child;
}

export declare function Stack(props: Layout & { gap?: number }): Element;
export declare function Row(props: Layout & { gap?: number }): Element;
export declare function Card(props: Layout): Element;
export declare function Heading(props: Layout): Element;
export declare function Text(props: Layout): Element;
export declare function Button(props: Layout & { onPress?: () => void | Promise<void> }): Element;
export declare function TextField(props: Labelled & { value: string; onChange?: (value: string) => void }): Element;
export declare function NumberField(props: Labelled & { value: number; onChange?: (value: number) => void }): Element;
export declare function DateField(props: Labelled & { value: string; onChange?: (value: string) => void }): Element;
export declare function Select(props: Labelled & { options: string[]; value: string; onChange?: (value: string) => void }): Element;
export declare function Checkbox(props: Labelled & { checked: boolean; onChange?: (checked: boolean) => void }): Element;
export declare function Segments(props: Labelled & { options: string[]; value: string; onChange?: (value: string) => void }): Element;
export declare function Table(props: Labelled & {
  columns: string[];
  rows: (string | number | boolean | null)[][];
  onRowPress?: (index: number) => void;
}): Element;
export declare function Drawing(props: { width: number; height: number; children?: Child }): Element;
export declare function Rect(props: Labelled & { x: number; y: number; width: number; height: number; onPress?: () => void }): Element;
export declare function Circle(props: Labelled & { cx: number; cy: number; r: number; onPress?: () => void }): Element;
export declare function Line(props: Labelled & { x1: number; y1: number; x2: number; y2: number; onPress?: () => void }): Element;
export declare function Path(props: Labelled & { d: string; onPress?: () => void }): Element;
export declare function Label(props: Labelled & { x: number; y: number; text: string; onPress?: () => void }): Element;

export declare function useState<T>(initial: T | (() => T)): [T, (next: T | ((previous: T) => T)) => void];
export declare function useQuery<T = unknown>(name: string, args?: Record<string, unknown>): T | undefined;
export declare function useAction<A = Record<string, unknown>, R = unknown>(name: string): (args?: A) => Promise<R>;
