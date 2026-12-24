const LEAST = 50, MOST = 100, LONGEST = 2 ** 31 - 1;

function start(run, ms, again) {
  if (view === null) throw new Error("timers start in the view: in an event, in useEffect or with useInterval; app.ts has none");
  if (view.timers.size >= MOST) throw new Error(`an App runs at most ${MOST} timers at once; clear those it no longer needs`);
  const id = ++view.handlers;
  view.timers.set(id, { run, ms: Math.min(Math.max(ms, LEAST), LONGEST), again });
  return id;
}

function fire(id) {
  const timer = view.timers.get(id);
  if (!timer) return;
  if (!timer.again) view.timers.delete(id);
  timer.run();
}

const frame = (run) => {
  callable("requestAnimationFrame", run);
  if (view === null) throw new Error("requestAnimationFrame runs in the view: in an event or in useEffect; app.ts has none");
  if (view.frames.size >= MOST) throw new Error(`an App asks for at most ${MOST} animation frames at once; ask for the next one inside the last`);
  view.frames.set(++view.handlers, run);
  return view.handlers;
};

function animate() {
  const now = performance.now();
  for (const [id, run] of [...view.frames]) if (view.frames.delete(id)) run(now);
}

const began = Date.now();
const callable = (name, run) => {
  if (typeof run !== "function") throw new Error(`${name} takes a function`);
};
const clear = (id) => void view?.timers.delete(id);

Object.assign(globalThis, {
  setTimeout(run, ms, ...args) {
    callable("setTimeout", run);
    return start(() => run(...args), Number(ms) || 0, false);
  },
  setInterval(run, ms, ...args) {
    callable("setInterval", run);
    if (!(ms >= LEAST)) throw new Error("setInterval takes 50 milliseconds or more; for motion use @keyframes or <canvas animate draw>");
    return start(() => run(...args), Number(ms), true);
  },
  requestAnimationFrame: frame,
  cancelAnimationFrame: (id) => void view?.frames.delete(id),
  performance: { now: () => Date.now() - began },
  clearTimeout: clear,
  clearInterval: clear,
});
