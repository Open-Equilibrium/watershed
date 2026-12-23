import {
  configureFontCdn,
  loadBundledFontBytes,
  resolveBundledFamilyFace,
  resolveLastResortFace,
  resolveMetricCompatFace,
  resolveScriptFallbackFace,
} from '@betteroffice/fonts';
configureFontCdn({ baseUrl: false });
const chinese = 'U+2E80-9FFF, U+F900-FAFF, U+FE30-FE4F, U+FF00-FF60';
const systemSerif = (face) => face.family === 'Noto Serif SC';
export function wordFonts() {
  const loader = (face) => (face ? () => loadFace(face) : undefined);
  return {
    resolve: (family, bold, italic) => loader(resolveMetricCompatFace(family, bold, italic)),
    resolveFamily: (family, bold, italic) => loader(resolveBundledFamilyFace(family, bold, italic)),
    resolveScriptFallback: (script, bold, italic) => loader(resolveScriptFallbackFace(script, bold, italic)),
    resolveLastResort: (family, bold, italic) => () =>
      loadFace(resolveLastResortFace(family, bold, italic, 'word')),
  };
}
export function presentationFace(family, bold, italic) {
  return (
    resolveMetricCompatFace(family, bold, italic) ??
    resolveBundledFamilyFace(family, bold, italic) ??
    resolveLastResortFace(family, bold, italic, 'powerpoint')
  );
}
export function sheetFace(family, bold, italic) {
  return (
    resolveMetricCompatFace(family, bold, italic) ??
    resolveBundledFamilyFace(family, bold, italic) ??
    resolveBundledFamilyFace(family, bold, false) ??
    resolveBundledFamilyFace(family, false, false)
  );
}
export function loadFace(face) {
  return loadBundledFontBytes(systemSerif(face) ? resolveScriptFallbackFace('cjk-sc', false, false) : face);
}
export async function drawnFaces(face, name, bytes, style) {
  const drawn = [new FontFace(name, bytes, style)];
  if (systemSerif(face))
    drawn.push(new FontFace(name, 'local("STSongti-SC-Regular")', { ...style, unicodeRange: chinese }));
  const loaded = await Promise.allSettled(drawn.map((one) => one.load()));
  return loaded.flatMap((one) => one.value ?? []);
}
