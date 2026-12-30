export function pagePrimitives(page) {
  return [
    ...page.primitives,
    ...(page.header?.primitives ?? []),
    ...(page.footer?.primitives ?? []),
    ...(page.noteAreas ?? []).flatMap((area) => [
      ...(area.separatorPrimitives ?? []),
      ...(area.primitives ?? []),
    ]),
  ];
}
export function mapPrimitives(page, map) {
  return {
    ...page,
    primitives: map(page.primitives),
    ...(page.header && { header: { ...page.header, primitives: map(page.header.primitives) } }),
    ...(page.footer && { footer: { ...page.footer, primitives: map(page.footer.primitives) } }),
    ...(page.noteAreas && {
      noteAreas: page.noteAreas.map((area) => ({
        ...area,
        ...(area.separatorPrimitives && { separatorPrimitives: map(area.separatorPrimitives) }),
        ...(area.primitives && { primitives: map(area.primitives) }),
      })),
    }),
  };
}
export function withWholeMissingGlyphs(page, measure) {
  if (!pagePrimitives(page).some(missing)) return page;
  const join = (primitives) =>
    primitives
      .reduce((joined, primitive) => {
        const previous = joined.at(-1);
        if (
          missing(previous) &&
          (missing(primitive) || joins(previous, primitive)) &&
          continues(previous, primitive)
        )
          joined[joined.length - 1] = {
            ...previous,
            text: previous.text + primitive.text,
            glyphs: [...previous.glyphs, ...shifted(primitive.glyphs, previous.text)],
            ...(primitive.docEnd === undefined ? {} : { docEnd: primitive.docEnd }),
          };
        else joined.push(primitive);
        return joined;
      }, [])
      .map((primitive) => (missing(primitive) ? fitted(primitive, measure) : primitive));
  const marks = join(page.primitives.slice(0, page.watermarkPrimitiveCount ?? 0));
  return {
    ...mapPrimitives(page, join),
    primitives: [...marks, ...join(page.primitives.slice(page.watermarkPrimitiveCount ?? 0))],
    ...(page.watermarkPrimitiveCount === undefined ? {} : { watermarkPrimitiveCount: marks.length }),
  };
}
function missing(primitive) {
  return primitive?.kind === 'glyphRun' && !primitive.rtl && primitive.glyphs.some((glyph) => !glyph.id);
}
function joins(previous, next) {
  return (
    next.kind === 'glyphRun' &&
    !next.rtl &&
    (/^[\u200D\uFE0E\uFE0F]+$/u.test(next.text) ||
      (previous.text.endsWith('\u200D') && /^\p{Extended_Pictographic}[\uFE0E\uFE0F]?$/u.test(next.text)))
  );
}
function continues(previous, next) {
  return (
    previous.docEnd !== undefined &&
    previous.docEnd === next.docStart &&
    previous.glyphs[0]?.y === next.glyphs[0]?.y &&
    (joins(previous, next) || style(previous) === style(next))
  );
}
function style(run) {
  return JSON.stringify({
    ...run,
    text: undefined,
    glyphs: undefined,
    docStart: undefined,
    docEnd: undefined,
    logicalOrder: undefined,
  });
}
function shifted(glyphs, before) {
  const offset = new TextEncoder().encode(before).length;
  return glyphs.map((glyph) => ({ ...glyph, cluster: glyph.cluster + offset }));
}
function fitted(run, measure) {
  const first = run.glyphs[0];
  const last = run.glyphs.at(-1);
  if (!first || !last) return run;
  const room = last.x + (last.advance ?? 0) - first.x;
  const font = run.fallbackFont ?? `${run.size}px sans-serif`;
  measure.font = font;
  const width = measure.measureText(run.text).width;
  if (width <= room || room <= 0) return run;
  return {
    ...run,
    fallbackFont: font.replace(/(\d+(?:\.\d+)?)px/u, (_, size) => `${(Number(size) * room) / width}px`),
  };
}
