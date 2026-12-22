import { resolveScriptFallbackFace } from '@betteroffice/fonts';
import { loadFace, presentationFace } from './fonts.js';
export function slideFonts(deck, fonts) {
  const faces = new Map();
  const names = new Map();
  const registered = new Set();
  const loads = new Map();
  const settled = new Set();
  const prepare = async (want, requested) => {
    const source = want.script
      ? resolveScriptFallbackFace(want.script, requested.bold, requested.italic)
      : presentationFace(want.family, requested.bold, requested.italic);
    if (!source) return;
    const style = {
      bold: requested.bold && source.weight === 700,
      italic: requested.italic && source.style === 'italic',
    };
    const css = names.get(wantKey(want)) ?? `slide-${names.size}`;
    const key = faceKey(want, style);
    names.set(wantKey(want), css);
    if (registered.has(key)) return;
    const buffer = await loadFace(source).catch(() => undefined);
    if (!buffer) return;
    const browser = await new FontFace(css, buffer, {
      weight: style.bold ? '700' : '400',
      style: style.italic ? 'italic' : 'normal',
    })
      .load()
      .catch(() => undefined);
    if (!browser) return;
    return () => {
      if (registered.has(key)) return;
      registered.add(key);
      fonts.add(browser);
      const face = {
        family: want.script ? css : want.family,
        ...style,
        bytes: new Uint8Array(buffer),
      };
      faces.set(want.script ? deck.registerFallbackFont(face) : deck.registerFont(face), {
        want,
        style,
        css,
      });
    };
  };
  const request = (want, style) => {
    const key = faceKey(want, style);
    const existing = loads.get(key);
    if (existing) return existing;
    const load = prepare(want, style).then((register) => {
      register?.();
      settled.add(key);
    });
    loads.set(key, load);
    return load;
  };
  const missing = (primitives) =>
    textRuns(primitives).flatMap((run) => {
      const face = faces.get(run.fontId);
      const style = { bold: run.bold, italic: run.italic };
      if (!face || sameStyle(face.style, style) || settled.has(faceKey(face.want, style))) return [];
      return [{ want: face.want, style }];
    });
  const rename = (primitive) => {
    if (primitive.kind === 'textBox')
      return {
        ...primitive,
        lines: primitive.lines.map((line) => ({
          ...line,
          runs: line.runs.map((run) => ({
            ...run,
            fontFamily: faces.get(run.fontId)?.css ?? run.fontFamily,
            glyphs: run.glyphs.some((glyph) => glyph.glyphId === 0) ? [] : run.glyphs,
          })),
        })),
      };
    if (primitive.kind === 'table' || primitive.kind === 'chart')
      return { ...primitive, primitives: primitive.primitives.map(rename) };
    return primitive;
  };
  return {
    load: async (text) => {
      const regular = { bold: false, italic: false };
      const families = text.families.length > 0 ? text.families : [{ name: 'Calibri', styles: [regular] }];
      const wants = [
        ...families.flatMap((family) =>
          family.styles.map((style) => ({ want: { family: family.name }, style })),
        ),
        ...text.scripts.map((script) => ({ want: { script }, style: regular })),
      ];
      const registers = await Promise.all(wants.map((entry) => prepare(entry.want, entry.style)));
      registers.forEach((register) => register?.());
      wants.forEach((entry) => {
        const key = faceKey(entry.want, entry.style);
        loads.set(key, Promise.resolve());
        settled.add(key);
      });
    },
    layout: async (index) => {
      const settle = async (rounds) => {
        const frame = deck.layoutSlide(index);
        const wanted = rounds === 0 ? [] : missing(frame.primitives);
        if (wanted.length === 0) return { ...frame, primitives: frame.primitives.map(rename) };
        await Promise.all(wanted.map((entry) => request(entry.want, entry.style)));
        return settle(rounds - 1);
      };
      return settle(2);
    },
  };
}
function textRuns(primitives) {
  return primitives.flatMap((primitive) => {
    if (primitive.kind === 'textBox') return primitive.lines.flatMap((line) => line.runs);
    if (primitive.kind === 'table' || primitive.kind === 'chart') return textRuns(primitive.primitives);
    return [];
  });
}
function wantKey(want) {
  return want.script ? `script:${want.script}` : `family:${want.family.toLowerCase()}`;
}
function faceKey(want, style) {
  return `${wantKey(want)}|${style.bold}|${style.italic}`;
}
function sameStyle(left, right) {
  return left.bold === right.bold && left.italic === right.italic;
}
