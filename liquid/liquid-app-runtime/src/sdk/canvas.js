const exact = (value) => {
  if (typeof value === "number" && value - value !== 0) throw new Error("a <canvas> command got a value that is not a finite number");
  return value;
};
const round = (value) => typeof exact(value) === "number" ? Math.round(value * 100) / 100 : value;

class Gradient {
  constructor(kind, line) { this.kind = kind; this.line = line.map(round); this.stops = []; }
  addColorStop(at, colour) { this.stops.push([at, colour]); }
}

class Drawing2D {
  constructor(width, height) {
    this.width = width;
    this.height = height;
    this.out = [];
    for (const setter of SETTERS) this["_" + setter] = undefined;
    Object.seal(this);
  }
  createLinearGradient(...line) { return new Gradient("linear", line); }
  createRadialGradient(...line) { return new Gradient("radial", line); }
  createConicGradient() { throw new Error("createConicGradient is not supported; use createRadialGradient"); }
  measureText() { throw new Error("measureText is not supported; place text with textAlign and textBaseline"); }
  getImageData() { throw new Error("getImageData is not supported; Apps cannot read pixels"); }
  putImageData() { throw new Error("putImageData is not supported; use fillRect"); }
}
const SETTERS = ["fillStyle", "strokeStyle", "lineWidth", "globalAlpha", "font", "textAlign", "textBaseline", "lineCap", "lineJoin", "shadowBlur", "shadowColor", "globalCompositeOperation"];
const MISSING = {
  filter: "use the CSS property filter on the canvas", shadowOffsetX: "draw the shadow as its own shape",
  shadowOffsetY: "draw the shadow as its own shape", lineDashOffset: "start the line elsewhere",
  miterLimit: "use lineJoin", imageSmoothingEnabled: "draw at the size of the picture",
  letterSpacing: "draw each letter", direction: "use textAlign",
};
for (const [name, hint] of Object.entries(MISSING)) {
  Object.defineProperty(Drawing2D.prototype, name, {
    set() { throw new Error(`the canvas has no ${name}; ${hint}`); },
  });
}
SETTERS.forEach((name, at) => {
  Object.defineProperty(Drawing2D.prototype, name, {
    get() { return this["_" + name]; },
    set(value) {
      if (this["_" + name] === value && !(value instanceof Gradient)) return;
      this["_" + name] = value;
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
    if (name === "restore" || name === "save") for (const setter of SETTERS) this["_" + setter] = undefined;
  };
});
Object.assign(Drawing2D.prototype, {
  fill(rule) { this.out.push(40, rule === "evenodd" ? 1 : 0); },
  clip() { this.out.push(41); },
  arc(x, y, r, from, to, back) { this.out.push(42, round(x), round(y), round(r), exact(from), exact(to), back ? 1 : 0); },
  ellipse(x, y, rx, ry, turn, from, to, back) { this.out.push(43, round(x), round(y), round(rx), round(ry), exact(turn), exact(from), exact(to), back ? 1 : 0); },
  roundRect(x, y, w, h, r) { this.out.push(44, round(x), round(y), round(w), round(h), round(Array.isArray(r) ? r[0] : r ?? 0)); },
  fillText(text, x, y, most) {
    if (most !== undefined) throw new Error("fillText takes text, x and y; choose a smaller font instead of a width");
    this.out.push(45, `${text}`, round(x), round(y));
  },
  strokeText(text, x, y) { this.out.push(46, `${text}`, round(x), round(y)); },
  drawImage(image, x, y, w, h, ...rest) {
    if (rest.length > 0) throw new Error("drawImage takes image, x, y, width, height; put one picture in each file");
    this.out.push(47, image, round(x), round(y), round(w ?? 0), round(h ?? 0));
  },
  setLineDash(dashes) { this.out.push(48, dashes.map(round)); },
  setTransform(a, b, c, d, e, f) { this.out.push(49, ...[a, b, c, d, e, f].map(exact)); },
  resetTransform() { this.out.push(49, 1, 0, 0, 1, 0, 0); },
});

