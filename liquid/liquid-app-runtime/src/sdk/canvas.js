const exact = (value) => {
  if (typeof value === "number" && value - value !== 0) throw new Error("a <canvas> command got a value that is not a finite number");
  return value;
};
const round = (value) => typeof exact(value) === "number" ? Math.round(value * 100) / 100 : value;

class Gradient {
  constructor(kind, line) { this.kind = kind; this.line = line.map(round); this.stops = []; }
  addColorStop(at, colour) { this.stops.push([at, colour]); }
}

const START = {
  fillStyle: "#000000", strokeStyle: "#000000", lineWidth: 1, globalAlpha: 1, font: "10px sans-serif", textAlign: "start", textBaseline: "alphabetic",
  lineCap: "butt", lineJoin: "miter", shadowBlur: 0, shadowColor: "rgba(0, 0, 0, 0)", globalCompositeOperation: "source-over",
};

const PACK = globalThis.__liquid_pixels;
const MOST_POINTS = 1048576;
const CHUNK = 8192;

function packed(data) {
  const parts = [];
  for (let at = 0; at < data.length; at += CHUNK) parts.push(String.fromCharCode.apply(null, data.subarray(at, at + CHUNK)));
  return PACK(parts.join(""));
}

globalThis.ImageData = class ImageData {
  constructor(...given) {
    const ready = given[0] instanceof Uint8ClampedArray;
    const [width, height = ready ? given[0].length / 4 / width : undefined] = ready ? given.slice(1) : given;
    if (![width, height].every((side) => Number.isInteger(side) && side > 0)) throw new Error("ImageData takes a whole width and height above 0");
    if (width * height > MOST_POINTS) throw new Error("ImageData has at most 1,048,576 pixels; make it smaller and scale the canvas with CSS");
    const data = ready ? given[0] : new Uint8ClampedArray(width * height * 4);
    if (data.length !== width * height * 4) throw new Error("ImageData takes four values for each pixel");
    for (const [name, value] of Object.entries({ width, height, data })) Object.defineProperty(this, name, { value, enumerable: true });
  }
};

class Drawing2D {
  constructor(width, height, canvas = null) {
    Object.assign(this, { width, height, canvas, out: [], reads: new Set(), held: { ...START }, saved: [] });
    Object.seal(this);
  }
  reset() {
    this.out.push(50);
    Object.assign(this, { held: { ...START }, saved: [] });
  }
  createLinearGradient(...line) { return new Gradient("linear", line); }
  createRadialGradient(...line) { return new Gradient("radial", line); }
  createConicGradient() { throw new Error("createConicGradient is not supported; use createRadialGradient"); }
  measureText() { throw new Error("measureText is not supported; place text with textAlign and textBaseline"); }
  getImageData() { throw new Error("getImageData is not supported; Apps cannot read pixels"); }
  createImageData(width, height) {
    if (width instanceof ImageData) return new ImageData(width.width, width.height);
    return new ImageData(Math.abs(Math.trunc(width)), Math.abs(Math.trunc(height)));
  }
  putImageData(image, x, y, ...part) {
    if (!(image instanceof ImageData)) throw new Error("putImageData takes what createImageData gives");
    if (part.length > 0) throw new Error("putImageData takes image, x and y; make a smaller image for a part of it");
    const { width, height, data } = image;
    this.out.push(51, Math.trunc(exact(Number(x))), Math.trunc(exact(Number(y))), width, height, packed(data));
  }
}
const SETTERS = Object.keys(START);
START.smooth = true;
const MISSING = {
  filter: "use the CSS property filter on the canvas", shadowOffsetX: "draw the shadow as its own shape",
  shadowOffsetY: "draw the shadow as its own shape", lineDashOffset: "start the line elsewhere",
  miterLimit: "use lineJoin",
  letterSpacing: "draw each letter", direction: "use textAlign",
};
for (const [name, hint] of Object.entries(MISSING)) {
  Object.defineProperty(Drawing2D.prototype, name, {
    set() { throw new Error(`the canvas has no ${name}; ${hint}`); },
  });
}
Object.defineProperty(Drawing2D.prototype, "imageSmoothingEnabled", {
  get() { return this.held.smooth; },
  set(value) {
    this.held.smooth = Boolean(value);
    this.out.push(13, value ? 1 : 0);
  },
});
SETTERS.forEach((name, at) => {
  Object.defineProperty(Drawing2D.prototype, name, {
    get() { return this.held[name]; },
    set(value) {
      if (value === "" || this.held[name] === value && !(value instanceof Gradient)) return;
      this.held[name] = value;
      this.out.push(at + 1, value instanceof Gradient ? { kind: value.kind, line: value.line, stops: value.stops } : round(value));
    },
  });
});
const CALLS = {
  beginPath: 0, closePath: 0, stroke: 0, save: 0, restore: 0, fillRect: 4, strokeRect: 4, clearRect: 4, rect: 4, moveTo: 2, lineTo: 2,
  quadraticCurveTo: 4, bezierCurveTo: 6, translate: 2, rotate: 1, scale: 2,
};
Object.entries(CALLS).forEach(([name, count], at) => {
  Drawing2D.prototype[name] = function (...args) {
    if (args.length < count) throw new Error(`${name}() takes ${count} numbers`);
    this.out.push(at + 20);
    for (let index = 0; index < count; index++) this.out.push(name === "rotate" || name === "scale" ? exact(args[index]) : round(args[index]));
    if (name === "save") this.saved.push({ ...this.held });
    if (name === "restore") this.held = this.saved.pop() ?? this.held;
  };
});
Object.assign(Drawing2D.prototype, {
  fill(...given) {
    const [path, odd] = pathAnd(given);
    if (path) this.out.push(...path.sent(), odd ? 1 : 0);
    else this.out.push(40, odd ? 1 : 0);
  },
  clip(...given) {
    const [path, odd] = pathAnd(given);
    if (path) this.out.push(...path.sent(), odd ? 4 : 3);
    else this.out.push(odd ? 56 : 41);
  },
  stroke(path) {
    if (path === undefined) this.out.push(22);
    else this.out.push(...pathAnd([path])[0].sent(), 2);
  },
  arc(x, y, r, from, to, back) { this.out.push(42, round(x), round(y), round(r), exact(from), exact(to), back ? 1 : 0); },
  ellipse(x, y, rx, ry, turn, from, to, back) { this.out.push(43, round(x), round(y), round(rx), round(ry), exact(turn), exact(from), exact(to), back ? 1 : 0); },
  roundRect(x, y, w, h, r) { this.out.push(44, round(x), round(y), round(w), round(h), round(Array.isArray(r) ? r[0] : r ?? 0)); },
  fillText(text, x, y, most) {
    if (most !== undefined) throw new Error("fillText takes text, x and y; choose a smaller font instead of a width");
    this.out.push(45, `${text}`, round(x), round(y));
  },
  strokeText(text, x, y) { this.out.push(46, `${text}`, round(x), round(y)); },
  drawImage(given, x, y, w, h, ...rest) {
    const source = given instanceof AppElement ? nodeOf(given) : null;
    const image = source ? given.getAttribute("src") : given;
    if (rest.length > 0) throw new Error("drawImage takes image, x, y, width, height; put one picture in each file");
    if (source?.type === "canvas") {
      if (typeof source.props.draw === "function") throw new Error("drawImage takes a <canvas> drawn with getContext, not one with the prop draw");
      if (!source.pen) return;
      flushed(source);
      this.reads.add(source);
      this.out.push(57, source.id, round(x), round(y), round(w ?? 0), round(h ?? 0));
      return;
    }
    if (/\.svg$/i.test(image)) throw new Error("drawImage takes PNG, JPEG, GIF, WebP and BMP files, not SVG; draw the shapes, or show the file in <img>");
    this.out.push(47, image, round(x), round(y), round(w ?? 0), round(h ?? 0));
  },
  setLineDash(dashes) { this.out.push(48, dashes.map(round)); },
  setTransform(a, b, c, d, e, f) { this.out.push(49, ...[a, b, c, d, e, f].map(exact)); },
  resetTransform() { this.out.push(49, 1, 0, 0, 1, 0, 0); },
});

const SAME = [1, 0, 0, 1, 0, 0];
const joined = ([a, b, c, d, e, f], [g, h, i, j, k, l]) =>
  [a * g + c * h, b * g + d * h, a * i + c * j, b * i + d * j, a * k + c * l + e, b * k + d * l + f];

class Path2D {
  #parts = [];
  constructor(given) {
    if (given instanceof Path2D) this.addPath(given);
    else if (given !== undefined) this.#parts.push([SAME, [55, `${given}`]]);
  }
  get out() {
    if (this.#parts.at(-1)?.[0] !== SAME) this.#parts.push([SAME, []]);
    return this.#parts.at(-1)[1];
  }
  addPath(path, by) {
    if (!(path instanceof Path2D)) throw new Error("addPath() takes a Path2D");
    const turn = ["a", "b", "c", "d", "e", "f"].map((name, at) => exact(Number(by?.[name] ?? SAME[at])));
    const more = path.#parts.map(([held, out]) => [by ? joined(turn, held) : [...held], [...out]]);
    this.#parts.push(...more);
  }
  sent() {
    return [52, ...this.#parts.flatMap(([by, out]) => [...out, 53, ...by]), 54];
  }
}
for (const name of ["closePath", "rect", "moveTo", "lineTo", "quadraticCurveTo", "bezierCurveTo", "arc", "ellipse", "roundRect"]) {
  Path2D.prototype[name] = Drawing2D.prototype[name];
}
globalThis.Path2D = Path2D;

function pathAnd(given) {
  const path = typeof given[0] === "object" ? given.shift() : null;
  if (path !== null && !(path instanceof Path2D)) throw new Error("a <canvas> draws a path of new Path2D()");
  return [path, given[0] === "evenodd"];
}

const LARGEST = 16777216;
const TOGETHER = LARGEST * 4;
const COLLECT = globalThis.__liquid_collect;
const HIDDEN = new Set();
const SAID = [];
let hidden = 0;
let painting = null;
let area = 0;

function hiddenCanvas() {
  const node = new Node("canvas", null);
  Object.assign(node, { props: {}, id: --hidden });
  HIDDEN.add(node.entry = { id: node.id, held: new WeakRef(node), area: 0 });
  weigh(node);
  return handle(node);
}

const hiddenNodes = () => [...HIDDEN].map(({ held }) => held.deref()).filter(Boolean);
const drawnNodes = () => [...view?.pens ?? [], ...hiddenNodes()];
const watched = () => (view?.follows ?? 0) + HIDDEN.size;

function crowded() {
  if (watched() > WATCHED) return `an App uses at most ${WATCHED} elements through ref or canvases out of sight; put the ref on the element around them, and make such a canvas once and draw on it again`;
  return area > TOGETHER ? "the canvases of an App have at most 67,108,864 pixels together; make them smaller, or make one once and draw on it again" : null;
}

function weigh(node) {
  const [width, height] = sizeOf(node);
  area += width * height - node.entry.area;
  node.entry.area = width * height;
  fit();
}

function fit() {
  for (const node of view?.spared ?? []) if (watched() > WATCHED) spare(node);
  if (!crowded()) return;
  drawings();
  COLLECT();
  swept();
  const problem = crowded();
  if (problem) throw new Error(problem);
}

function swept() {
  for (const entry of HIDDEN) {
    if (entry.held.deref()) continue;
    HIDDEN.delete(entry);
    area -= entry.area;
    SAID.push([entry.id, "draw", 0, 0, []]);
  }
}

function sideOf(node, name) {
  const held = node.sides?.[name];
  return held && held.base === node.props[name] ? held.value : node.props[name];
}

function sizeOf(node) {
  const [width, height] = [["width", 300], ["height", 150]].map(([name, usual]) => {
    const given = Number.parseInt(sideOf(node, name), 10);
    return given >= 0 ? given : usual;
  });
  if (width * height > LARGEST) throw new Error(`a <canvas> has at most 16,777,216 pixels; make width and height smaller`);
  return [width, height];
}

function penOf(node, kind) {
  if (node.type !== "canvas") throw new Error(`a <${node.type}> has no getContext; only a <canvas> has`);
  if (kind !== "2d") throw new Error(`a <canvas> has the context "2d", not ${JSON.stringify(kind)}`);
  if (typeof node.props.draw === "function") throw new Error("a <canvas> takes either the prop draw or getContext");
  if (!node.pen) {
    node.pen = new Drawing2D(...sizeOf(node), handle(node));
    node.pen.reset();
  }
  if (node.id >= 0 && !view.pens.has(node)) {
    view.pens.add(track(node));
    node.entry ??= { area: 0 };
    weigh(node);
  }
  return node.pen;
}

function resized(node) {
  const [width, height] = sizeOf(node);
  if (node.pen.width === width && node.pen.height === height) return;
  Object.assign(node.pen, { width, height });
  node.pen.reset();
  if (view.pens.has(node)) weigh(node);
}

function flushed(node) {
  if (node.pen.out.length === 0) return;
  if (painting?.reads.has(node)) throw new Error("the prop draw shows one state of a canvas in each frame; draw on it before the first drawImage, or use getContext through a ref");
  for (const other of drawnNodes()) if (other !== node && other.pen?.reads.has(node)) flushed(other);
  const { width, height, out, reads } = node.pen;
  reads.clear();
  SAID.push([node.id, "draw", width, height, out.splice(0)]);
}

function drawings() {
  for (const node of view?.pens ?? []) {
    if (node.order >= 0) continue;
    view.pens.delete(node);
    area -= node.entry.area;
    node.entry.area = 0;
  }
  for (const node of drawnNodes()) if (node.pen) flushed(node);
}

globalThis.getComputedStyle = (element) => {
  const node = nodeOf(element);
  if (node.type !== "canvas") throw new Error("getComputedStyle takes a <canvas>, to read custom properties for a drawing; write other styles in the stylesheet");
  return {
    getPropertyValue(name) {
      if (!`${name}`.startsWith("--")) throw new Error(`getComputedStyle reads custom properties such as --ink, not ${name}`);
      return view.themes[view.canvases.indexOf(node)]?.[name] ?? "";
    },
  };
};
