import {
  buildResidentRegionLayoutRequest,
  getLayoutKernelInputs,
  workerLayoutComputation,
} from '@betteroffice/docx/editor';
import { createRustMeasureSource } from '@betteroffice/docx/layout';
import {
  applyFrameDelta,
  decodeFrameDelta,
  encodeDisplayListFrameExtras,
  GlyphCache,
  rasterizeDisplayPageToBackBuffer,
} from '@betteroffice/docx/layout/render';
import { createYrsPositionProjection, createYrsSession } from '@betteroffice/docx/yrs';
import { loadFace, sheetFace, wordFonts } from './fonts.js';
import { maxImageSide } from './vector_pictures.js';
import { withWholeMissingGlyphs } from './word_glyphs.js';
import { createBitmapImageResolver, intrinsicSource } from './word_images.js';
import { layerFont } from './word_layer.js';
import { pageText, positionTarget } from './word_text.js';
import { PreviewError } from './failure.js';
const bundledScripts = new Set(['cjk-sc', 'cjk-tc', 'cjk-jp', 'cjk-kr', 'arabic', 'hebrew']);
const firstPages = 3;
const stepBudget = 24;
const keptAround = 10;
export async function openWordDocument(bytes, fonts) {
  const session = await createYrsSession();
  const document = session.openDocx(bytes, true, { mediaTokens: true }).document;
  const settings = document.package.settings;
  const measure = createRustMeasureSource({
    engine: {
      registerFont: (font) => session.registerFont(font),
      registerSubstituteFont: (id, family) => session.registerSubstituteFont(id, family),
      clearFonts: () => session.clearFonts(),
    },
    bundled: wordFonts(),
  });
  measure.setCompat(settings?.compatibilityFlags);
  const request = buildResidentRegionLayoutRequest(document, 0, {
    themeColors: Object.fromEntries(
      Object.entries(document.package.theme?.colorScheme ?? {}).filter((entry) => entry[1] !== undefined),
    ),
    defaultTabStopTwips: settings?.defaultTabStop ?? null,
    numericIds: {},
    mediaTokens: true,
  });
  const requirements = JSON.parse(session.layoutFontRequirementsJson(JSON.stringify(request))).map(({ scripts, ...requirement }) => ({
    ...requirement,
    ...(scripts ? { scripts: scripts.filter((script) => bundledScripts.has(script)) } : {}),
  }));
  await Promise.all([
    measure.prepareFontRequirements(requirements),
    fonts && addCanvasFaces(fonts, requirements),
  ]);
  const measurement = measure.measurementConfigForRequirements(requirements);
  if (!measurement) throw new PreviewError('word-fonts-unprepared');
  const input = JSON.stringify({ ...request, measurement });
  const resolvedCommentIds = (document.package.document.comments ?? [])
    .filter((comment) => (comment.done || comment.status === 'resolved') && comment.parentId === undefined)
    .map((comment) => comment.id);
  const display = (previous, reply) => {
    const layout = workerLayoutComputation(reply).layout;
    session.setDisplayWindow(0, firstPages);
    const extras = encodeDisplayListFrameExtras({
      measured: [],
      options: {},
      layout,
      fontChains: measurement.fontChains,
      ...(getLayoutKernelInputs(layout)?.headersFooters
        ? { headersFooters: getLayoutKernelInputs(layout).headersFooters }
        : {}),
      resolvedCommentIds,
    });
    return applyFrameDelta(
      previous,
      decodeFrameDelta(session.buildDisplayListFrame(extras, previous?.frameEpoch ?? 0)),
    );
  };
  const prefix = session.layoutDocumentWithRegionsPrefixRetainedJson(input, firstPages);
  const retained = { frame: display(null, prefix) };
  if (retained.frame.displayList.pages.length === 0) throw new PreviewError('word-no-pages');
  const layout = { loading: JSON.parse(prefix).provisional ?? false, begun: false, cost: 3 };
  const built = (index) => {
    const page = retained.frame.displayList.pages[index];
    if (!page?.unbuilt) return page;
    retained.frame = applyFrameDelta(
      retained.frame,
      decodeFrameDelta(session.buildDisplayPagesFrame([index], retained.frame.frameEpoch)),
    );
    return retained.frame.displayList.pages[index];
  };
  const release = (painted) => {
    if (layout.loading) return;
    const far = retained.frame.displayList.pages.flatMap((page, index) =>
      !page.unbuilt && Math.abs(painted - index) > keptAround ? [index] : [],
    );
    if (far.length === 0) return;
    const frame = session.releaseDisplayPagesFrame(far, retained.frame.frameEpoch);
    if (frame) retained.frame = applyFrameDelta(retained.frame, decodeFrameDelta(frame));
  };
  const complete = (reply) => {
    const before = retained.frame.displayList.pages;
    retained.frame = display(retained.frame, reply);
    layout.loading = false;
    const pages = retained.frame.displayList.pages;
    return {
      done: true,
      pages: pages.map(pageSize),
      kept: pages.map((page, index) => {
        const was = before[index];
        return was === page || (!!was?.unbuilt && !!page.unbuilt);
      }),
    };
  };
  const glyphCache = new GlyphCache({
    provider: (font, glyph) => {
      if (glyph === 0) throw new Error('No bundled face has this glyph');
      return session.outlineGlyphJson(font, glyph);
    },
  });
  const images = createBitmapImageResolver((token) => session.mediaSource(token));
  const surface = new OffscreenCanvas(1, 1);
  const fitting = new OffscreenCanvas(1, 1).getContext('2d');
  const painted = new WeakMap();
  const textMeasure = layerMeasure();
  const texts = new WeakMap();
  const projection = { value: undefined };
  return {
    pages: () => retained.frame.displayList.pages,
    loading: () => layout.loading,
    built,
    step: () => {
      if (!layout.loading) {
        const pages = retained.frame.displayList.pages;
        return { done: true, pages: pages.map(pageSize), kept: pages.map(() => true) };
      }
      if (!layout.begun) {
        layout.begun = true;
        const begun = session.beginRegionLayout(input);
        return begun.layoutJson === undefined ? { done: false } : complete(begun.layoutJson);
      }
      const blocks = Math.min(8192, Math.max(1, Math.round(stepBudget / layout.cost)));
      const started = performance.now();
      const progress = session.resumeRegionLayout(blocks);
      layout.cost = layout.cost * 0.7 + ((performance.now() - started) / blocks) * 0.3;
      return progress.layoutJson === undefined ? { done: false } : complete(progress.layoutJson);
    },
    paint: async (index, scale, ratio, signal) => {
      if (signal.aborted) return undefined;
      release(index);
      const page = built(index);
      if (!page) return undefined;
      const paintable =
        painted.get(page) ?? withIntrinsicTiles(fitting ? withWholeMissingGlyphs(page, fitting) : page);
      painted.set(page, paintable);
      const context = surface.getContext('2d');
      const width = Math.ceil(page.width * ratio * scale);
      const height = Math.ceil(page.height * ratio * scale);
      if (surface.width !== width) surface.width = width;
      if (surface.height !== height) surface.height = height;
      if (context) context.imageSmoothingQuality = 'medium';
      const sizes = pictureSizes(paintable, ratio * scale);
      await rasterizeDisplayPageToBackBuffer(
        surface,
        scaleTiledPictures(paintable, images.tileScale),
        { glyphCache, resolveImage: images.resolve },
        ratio,
        scale,
      );
      const vectors = images.vectors(sizes);
      images.trim();
      if (signal.aborted) return undefined;
      return { bitmap: surface.transferToImageBitmap(), vectors };
    },
    vectors: (bitmaps) => images.provide(bitmaps),
    text: (index) => {
      const page = built(index);
      if (!page || !textMeasure) return [];
      const cached = texts.get(page);
      if (cached) return cached;
      const spans = pageText(page, textMeasure);
      texts.set(page, spans);
      return spans;
    },
    target: (name) => {
      projection.value ??= createYrsPositionProjection(session, 'body');
      const position = projection.value?.bookmarkPosition(name) ?? undefined;
      if (position !== undefined) return positionTarget(retained.frame.displayList.pages, position, built);
      return name === '_top' ? { index: 0, y: 0 } : undefined;
    },
  };
}
async function addCanvasFaces(fonts, requirements) {
  const faces = new Map();
  for (const { family, bold, italic } of requirements) {
    const face = sheetFace(family, bold, italic);
    if (!face || face.script?.startsWith('cjk-')) continue;
    const key = `${family}\u0000${face.weight}\u0000${face.style}`;
    if (faces.has(key)) continue;
    faces.set(
      key,
      loadFace(face).then((source) =>
        new FontFace(family, source, {
          weight: face.weight === 700 ? '700' : '400',
          style: face.style === 'italic' ? 'italic' : 'normal',
        }).load(),
      ),
    );
  }
  await Promise.all(
    [...faces.values()].map((face) => face.then((loaded) => void fonts.add(loaded)).catch(() => undefined)),
  );
}
function mapTiledPictures(page, map) {
  const visit = (primitives) =>
    primitives.map((primitive) => {
      if (primitive.kind !== 'shape' || primitive.fillPaint?.kind !== 'picture') return primitive;
      const fill = primitive.fillPaint;
      const source = fill.pictureSrc ?? fill.pictureRelId;
      if (fill.pictureFillMode !== 'tile' || !source) return primitive;
      const next = map(fill, source);
      return next ? { ...primitive, fillPaint: next } : primitive;
    });
  return {
    ...page,
    primitives: visit(page.primitives),
    ...(page.header && { header: { ...page.header, primitives: visit(page.header.primitives) } }),
    ...(page.footer && { footer: { ...page.footer, primitives: visit(page.footer.primitives) } }),
    ...(page.noteAreas && {
      noteAreas: page.noteAreas.map((area) => ({
        ...area,
        ...(area.separatorPrimitives && { separatorPrimitives: visit(area.separatorPrimitives) }),
        ...(area.primitives && { primitives: visit(area.primitives) }),
      })),
    }),
  };
}
export function withIntrinsicTiles(page) {
  return mapTiledPictures(page, (fill, source) => ({
    ...fill,
    pictureSrc: intrinsicSource(source),
  }));
}
export function scaleTiledPictures(page, scaleFor) {
  return mapTiledPictures(page, (fill, source) => {
    const scale = scaleFor(source);
    if (!scale) return undefined;
    return {
      ...fill,
      pictureTile: {
        ...fill.pictureTile,
        scaleX: finite(fill.pictureTile?.scaleX, 1) * scale.x,
        scaleY: finite(fill.pictureTile?.scaleY, 1) * scale.y,
      },
    };
  });
}
export function pictureSizes(page, density) {
  const sizes = new Map();
  const primitives = [
    ...page.primitives,
    ...(page.header?.primitives ?? []),
    ...(page.footer?.primitives ?? []),
    ...(page.noteAreas ?? []).flatMap((area) => [
      ...(area.separatorPrimitives ?? []),
      ...(area.primitives ?? []),
    ]),
  ];
  const record = (source, drawnWidth, drawnHeight, crop) => {
    if (!source) return;
    const visibleX = 1 - finite(crop?.left) - finite(crop?.right);
    const visibleY = 1 - finite(crop?.top) - finite(crop?.bottom);
    const width = (drawnWidth * density) / visibleX;
    const height = (drawnHeight * density) / visibleY;
    const longest = Math.max(width, height);
    if (!(visibleX > 0 && visibleY > 0 && width > 0 && height > 0 && Number.isFinite(longest))) return;
    const shrink = Math.min(1, maxImageSide / longest);
    const previous = sizes.get(source);
    sizes.set(source, {
      width: Math.max(previous?.width ?? 1, Math.round(width * shrink)),
      height: Math.max(previous?.height ?? 1, Math.round(height * shrink)),
    });
  };
  for (const primitive of primitives) {
    if (primitive.kind === 'image') {
      record(
        primitive.relId,
        finite(primitive.contentFrame?.w, primitive.w),
        finite(primitive.contentFrame?.h, primitive.h),
        primitive.crop,
      );
      continue;
    }
    if (primitive.kind !== 'shape' || primitive.fillPaint?.kind !== 'picture') continue;
    const fill = primitive.fillPaint;
    const source = fill.pictureSrc ?? fill.pictureRelId;
    if (!source || fill.pictureFillMode === 'tile' || !(primitive.w > 0) || !(primitive.h > 0)) continue;
    const stretch = fill.pictureStretchRect;
    const width = primitive.w * (1 - clampStretch(stretch?.left) - clampStretch(stretch?.right));
    const height = primitive.h * (1 - clampStretch(stretch?.top) - clampStretch(stretch?.bottom));
    record(source, width, height, fill.pictureSrcRect);
  }
  return sizes;
}
function finite(value, fallback = 0) {
  return value !== undefined && Number.isFinite(value) ? value : fallback;
}
function clampStretch(value) {
  return Math.min(10, Math.max(-10, finite(value)));
}
export function pageSize(page) {
  return { width: page.width, height: page.height, background: page.background };
}
function layerMeasure() {
  const context = new OffscreenCanvas(1, 1).getContext('2d');
  if (!context) return undefined;
  const size = 100;
  context.font = `${size}px ${layerFont}`;
  const metrics = context.measureText('Hg');
  return {
    width: (text) => context.measureText(text).width / size,
    ascent: metrics.fontBoundingBoxAscent / size,
    descent: metrics.fontBoundingBoxDescent / size,
  };
}
