function cell(make) {
  if (owner === null) throw new Error("hooks run only while an App view renders");
  owner.cells ??= [];
  const at = owner.at++;
  if (at === owner.cells.length) owner.cells.push(make(view.cells++));
  return owner.cells[at];
}

const same = (a, b) => Array.isArray(a) && Array.isArray(b) && a.length === b.length && a.every((value, at) => Object.is(value, b[at]));

export function useState(initial) {
  const held = cell(() => {
    const made = { value: typeof initial === "function" ? initial() : initial };
    made.set = (next) => {
      const value = typeof next === "function" ? next(made.value) : next;
      if (Object.is(value, made.value)) return;
      made.value = value;
      view.dirty = true;
    };
    return made;
  });
  return [held.value, held.set];
}

export const useRef = (initial) => cell(() => ({ current: initial }));

export function useMemo(make, deps) {
  const held = cell(() => ({ deps: null, value: null }));
  if (!same(held.deps, deps)) Object.assign(held, { value: make(), deps });
  return held.value;
}

function effect(run, deps, rank) {
  const held = cell(() => ({ deps: null, clean: null, rank }));
  if (!same(held.deps, deps)) view.effects.push([held, run, deps]);
}

export const useEffect = (run, deps) => effect(run, deps, LATE);
export const useLayoutEffect = (run, deps) => effect(run, deps, LAYOUT);
export const useCallback = (run, deps) => useMemo(() => run, deps);

export function useReducer(reduce, start, begin) {
  const held = cell(() => {
    const made = { value: begin ? begin(start) : start, reduce };
    made.send = (action) => {
      const value = made.reduce(made.value, action);
      if (Object.is(value, made.value)) return;
      made.value = value;
      view.dirty = true;
    };
    return made;
  });
  held.reduce = reduce;
  return [held.value, held.send];
}

export function useId() {
  return cell((at) => ({ id: `_r_${at.toString(32)}_` })).id;
}

export function createContext(fallback) {
  const context = ({ children }) => children;
  return Object.assign(context, { fallback, Provider: context, Consumer: ({ children }) => children(useContext(context)) });
}

export function useContext(context) {
  if (owner === null) throw new Error("hooks run only while an App view renders");
  for (let up = owner.parent; up; up = up.parent) if (up.type === context) return up.given.value;
  return context.fallback;
}

export function use(context) {
  if (typeof context?.Provider !== "function") throw new Error("use() takes a context; for data use useQuery, and await a promise in useEffect or in onClick");
  return useContext(context);
}

export function useImperativeHandle(ref, make, deps) {
  effect(() => {
    if (!ref) return undefined;
    return lend(ref, make()) ?? (() => void lend(ref, null));
  }, deps && [...deps, ref], HANDLES);
}

export const forwardRef = (render) => ({ ref, ...props }) => render(props, ref ?? null);
export const memo = (component) => (props) => component(props);

export function useInterval(run, ms) {
  const held = cell(() => ({ timer: 0, ms: 0, run: null }));
  const paused = run === null || run === false || ms === null;
  if (!paused && (typeof run !== "function" || typeof ms !== "number" || !(ms >= LEAST))) {
    throw new Error("useInterval takes 50 milliseconds or more, or null to stop; for motion use @keyframes or <canvas draw>");
  }
  held.run = run;
  if (held.timer && (paused || held.ms !== ms)) {
    view.timers.delete(held.timer);
    held.timer = 0;
  }
  if (!paused && !held.timer) held.timer = start(() => held.run(), held.ms = ms, true);
}

export function useQuery(name, args) {
  const held = cell((slot) => {
    const made = { slot: view.spare.pop() ?? slot, key: null, value: undefined, error: null };
    view.slots.set(made.slot, made);
    return made;
  });
  if (++view.queries > QUERIES) throw new Error(`App follows more than ${QUERIES} queries in one view; read several rows with one query`);
  const key = JSON.stringify([name, args ?? null]);
  if (held.key !== key) {
    const answer = request({ op: "watch", slot: held.slot, name, args: args ?? null });
    Object.assign(held, { key, value: answer.pending ? undefined : answer.value, error: null });
  }
  if (held.error !== null) throw new Error(held.error);
  return held.value;
}

export function useAction(name) {
  if (owner === null) throw new Error("hooks run only while an App view renders");
  return async (args) => request({ op: "action", name, args: args ?? {}, pressed: view.pressed });
}
