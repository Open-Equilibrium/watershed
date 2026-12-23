'use strict';
const DIAGRAM_ELEMENTS = new Set([
  'svg', 'g', 'path', 'rect', 'circle', 'ellipse', 'polygon', 'text', 'tspan', 'title', 'desc',
]);
const DIAGRAM_BARRED = /^(?:on.*|(?:xlink:)?href|src|srcset)$/i;
const DIAGRAM_OUTSIDE = /url\s*\(|image-set|@import|\\/i;
const DIAGRAM_PIXELS = 16_000_000;
const DIAGRAM_LONGEST = 3072;
const DIAGRAM_SIDE = 16384;
const SVG = 'http://www.w3.org/2000/svg';

function cleanDiagram(markup) {
  const root = new DOMParser().parseFromString(markup, 'image/svg+xml').documentElement;
  if (root.localName !== 'svg' || root.querySelector('parsererror')) throw new Error('The diagram could not be rendered.');
  for (const element of [root, ...root.querySelectorAll('*')]) {
    if (element.namespaceURI !== SVG || !DIAGRAM_ELEMENTS.has(element.localName)) {
      element.remove();
      continue;
    }
    for (const { name, value } of [...element.attributes]) {
      if (DIAGRAM_BARRED.test(name) || DIAGRAM_OUTSIDE.test(value)) element.removeAttribute(name);
    }
  }
  return root;
}

function setFormulas(root, formulas) {
  for (const [at, place] of [...root.querySelectorAll('.pele-math')].entries()) {
    const formula = formulas[place.firstElementChild?.dataset.formula];
    if (!formula) continue;
    const drawn = (name, attributes) => {
      const element = root.ownerDocument.createElementNS(SVG, name);
      for (const [key, value] of Object.entries({ width: '100%', height: '100%', ...attributes })) element.setAttribute(key, value);
      return element;
    };
    const mask = drawn('mask', { id: `formula-${at}` });
    mask.append(drawn('image', { href: `data:image/png;base64,${formula.image}` }));
    place.replaceChildren(mask, drawn('rect', { fill: 'currentColor', mask: `url(#formula-${at})` }));
  }
}

async function diagramPicture(root, { width, height }, { density, large, colors }) {
  const scale = Math.min(
    large ? DIAGRAM_LONGEST / Math.max(width, height) : density,
    Math.sqrt(DIAGRAM_PIXELS / (width * height)),
    DIAGRAM_SIDE / Math.max(width, height),
  );
  const canvas = document.createElement('canvas');
  canvas.width = Math.max(1, Math.round(width * scale));
  canvas.height = Math.max(1, Math.round(height * scale));
  root.setAttribute('width', canvas.width);
  root.setAttribute('height', canvas.height);
  for (const name of ['max-width', 'height']) root.style.removeProperty(name);
  for (const [name, value] of Object.entries(colors)) root.style.setProperty(`--pele-${name}`, value);
  const image = new Image();
  image.src = `data:image/svg+xml;charset=utf-8,${encodeURIComponent(new XMLSerializer().serializeToString(root))}`;
  await image.decode();
  const pen = canvas.getContext('2d', { willReadFrequently: true });
  if (large) {
    pen.fillStyle = colors.bg;
    pen.fillRect(0, 0, canvas.width, canvas.height);
  }
  pen.drawImage(image, 0, 0, canvas.width, canvas.height);
  const picture = canvas.toDataURL('image/png').split(',')[1];
  if (picture) return picture;
  const sizes = `canvas ${canvas.width} × ${canvas.height}, drawing ${width} × ${height}, scale ${scale}`;
  throw Object.assign(new Error(`The diagram gave no picture (${sizes}).`), { again: true });
}

function startDiagrams(_, tell) {
  const draw = async ({ source, room, font, mono, formulas, ...wish }) => {
    const wanted = new Map();
    const options = {
      links: false,
      images: false,
      autoDirection: false,
      fontFamily: font,
      fontFamilyMono: mono,
      math: (tex, size) => {
        const key = `${size}:${tex}`;
        if (!formulas) wanted.set(key, { key, tex, size });
        const at = Object.keys(formulas ?? {}).indexOf(key);
        return at < 0 ? null : { ...formulas[key], svg: `<g data-formula="${at}"/>` };
      },
    };
    const natural = pele.render(source, options);
    const drawn = room < natural.width ? pele.render(source, { ...options, maxWidth: room }) : natural;
    if (wanted.size) return tell({ type: 'formulas', wanted: [...wanted.values()] });
    const root = cleanDiagram(drawn.svg);
    const fixed = root.style.maxWidth !== '100%';
    if (formulas) setFormulas(root, Object.values(formulas));
    const { width, height } = drawn;
    tell({ type: 'drawn', image: await diagramPicture(root, drawn, wish), width, height, natural: natural.width, fixed });
  };
  return {
    draw: (wish) =>
      draw(wish).catch((cause) => tell({ type: 'failed', message: `${cause?.message ?? cause}`, again: cause?.again === true })),
  };
}
