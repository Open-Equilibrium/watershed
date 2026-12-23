import {
  initWasm,
  needsElementDecode,
  openPresentation,
  paintSlide,
  presentationImageBlob,
} from '@betteroffice/pptx';
import { slideFonts } from './slide_fonts.js';
import { cappedVectorSize, intrinsicTileScale, maxImageSide } from './vector_pictures.js';
import { deckText } from './slide_text.js';
import { officeImageBitmap } from './image_bitmap.js';
import { serveWorker, Transfer } from './worker_calls.js';
import { PreviewError } from './failure.js';
const engine = new URL('../pptx/dist/generated/pptx_wasm_lean_bg.wasm', import.meta.url);
const emuPerPixel = 9525;
const maxBitmapPixels = 3840 * 2160;
const maxBitmapSide = 16384;
const shadowPixelsPerPixel = 16;
const pictureBudget = 128 * 1024 * 1024;
const state = { deck: undefined };
serveWorker({
  open: async (input) => {
    if (state.deck) throw new Error('The worker already holds a deck');
    await initWasm(engine);
    const bytes = new Uint8Array(input.bytes);
    const handle = openPresentation(bytes);
    const snapshot = handle.snapshot();
    const text = deckText(bytes, snapshot);
    const fonts = slideFonts(handle, workerFonts());
    await fonts.load(text);
    state.deck = createDeck(handle, fonts.layout);
    const size = {
      width: snapshot.widthEmu / emuPerPixel,
      height: snapshot.heightEmu / emuPerPixel,
    };
    return snapshot.slides.map((slide, index) => ({
      ...size,
      hidden: text.hidden[index] ?? false,
      notes: slide.notes?.trim() || undefined,
    }));
  },
  paint: async (input, signal) => {
    const deck = required();
    const painted = await deck.paint(input.index, input.density, signal).finally(deck.trim);
    return painted.kind === 'painted' ? new Transfer(painted, [painted.bitmap]) : painted;
  },
  vectors: (input) => required().vectors(input),
});
function required() {
  if (!state.deck) throw new Error('The worker holds no deck');
  return state.deck;
}
function workerFonts() {
  if (!('fonts' in self)) throw new PreviewError('presentation-no-worker-fonts');
  return self.fonts;
}
function createDeck(handle, layout) {
  const frames = new Map();
  const pictures = new Map();
  const drawn = new Map();
  const surface = new OffscreenCanvas(1, 1);
  const frame = (index) => {
    const cached = frames.get(index);
    if (cached) return cached;
    const laid = layout(index).catch(() => undefined);
    frames.set(index, laid);
    return laid;
  };
  const decode = async (asset) => {
    const blob = presentationImageBlob(handle.mediaBytes(asset));
    if (needsElementDecode(blob))
      return { kind: 'vector', blob, bitmap: undefined, size: undefined, failed: false };
    const source = await officeImageBitmap(blob).catch(() => undefined);
    if (!source) return { kind: 'missing' };
    const size = { width: source.width, height: source.height };
    return { kind: 'bitmap', bitmap: await bounded(source), size };
  };
  const picture = (asset) => {
    const cached = pictures.get(asset);
    if (cached) return cached;
    const decoded = decode(asset).catch(() => ({ kind: 'missing' }));
    pictures.set(asset, decoded);
    return decoded;
  };
  const tileScale = async (primitive) => {
    if (primitive.kind === 'table' || primitive.kind === 'chart') {
      const primitives = [];
      for (const child of primitive.primitives) primitives.push(await tileScale(child));
      return { ...primitive, primitives };
    }
    if (primitive.kind !== 'image' || !primitive.tile || !primitive.assetId) return primitive;
    const found = await picture(primitive.assetId);
    if (found.kind === 'missing') return primitive;
    const scale = intrinsicTileScale(found.size, found.bitmap);
    if (!scale) return primitive;
    return {
      ...primitive,
      tile: {
        ...primitive.tile,
        scaleX: primitive.tile.scaleX * scale.x,
        scaleY: primitive.tile.scaleY * scale.y,
      },
    };
  };
  return {
    paint: async (index, density, signal) => {
      const laid = await frame(index);
      if (!laid) return { kind: 'failed' };
      if (signal.aborted) return { kind: 'cancelled' };
      const scale = Math.min(
        density,
        Math.sqrt(maxBitmapPixels / (laid.width * laid.height)),
        maxBitmapSide / Math.max(laid.width, laid.height),
      );
      const canvas = surface;
      const width = Math.max(1, Math.round(laid.width * scale));
      const height = Math.max(1, Math.round(laid.height * scale));
      if (canvas.width !== width) canvas.width = width;
      if (canvas.height !== height) canvas.height = height;
      const context = canvas.getContext('2d');
      if (!context) return { kind: 'failed' };
      context.reset();
      const needs = vectorSizes(laid.primitives, scale);
      const wanted = new Map();
      const resolveImage = async (asset) => {
        if (signal.aborted) return null;
        const found = await picture(asset);
        if (found.kind === 'bitmap') {
          drawn.delete(asset);
          drawn.set(asset, found.bitmap);
          return found.bitmap;
        }
        if (found.kind === 'missing' || found.failed) return null;
        const request = vectorRequestFor(asset, found.blob, found.bitmap, found.size, needs.get(asset));
        if (request) wanted.set(asset, request);
        if (found.bitmap) {
          drawn.delete(asset);
          drawn.set(asset, found.bitmap);
        }
        return found.bitmap ?? null;
      };
      const options = {
        resolveImage,
        maxShadowPixels: canvas.width * canvas.height * shadowPixelsPerPixel,
      };
      const attempt = (list) =>
        paintSlide(context, list, scale, 1, options).then(
          () => true,
          () => false,
        );
      const primitives = [];
      for (const primitive of laid.primitives) primitives.push(await tileScale(primitive));
      const scaled = { ...laid, primitives };
      const shadowed = await attempt(scaled);
      if (!shadowed) await new Promise((resolve) => setTimeout(resolve));
      if (signal.aborted) return { kind: 'cancelled' };
      const done = shadowed || (await attempt(withoutShadows(scaled)));
      if (!done) return { kind: 'failed' };
      if (signal.aborted) return { kind: 'cancelled' };
      return {
        kind: 'painted',
        bitmap: canvas.transferToImageBitmap(),
        vectors: [...wanted.values()],
      };
    },
    trim: () => {
      [...drawn].reduce(
        (total, [asset, bitmap]) => {
          if (total <= pictureBudget) return total;
          const freed = pixelBytes(bitmap);
          bitmap.close();
          drawn.delete(asset);
          pictures.delete(asset);
          return total - freed;
        },
        [...drawn.values()].reduce((total, bitmap) => total + pixelBytes(bitmap), 0),
      );
    },
    vectors: (bitmaps) =>
      Promise.all(
        bitmaps.map(async (entry) => {
          const found = await picture(entry.asset);
          if (found.kind !== 'vector') return entry.bitmap?.close();
          if (entry.size) found.size ??= entry.size;
          if (found.bitmap && (!entry.bitmap || covers(found.bitmap, entry.bitmap)))
            return entry.bitmap?.close();
          found.bitmap?.close();
          drawn.delete(entry.asset);
          found.bitmap = entry.bitmap;
          found.failed = !entry.bitmap;
          if (entry.bitmap) drawn.set(entry.asset, entry.bitmap);
        }),
      ).then(() => undefined),
  };
}
function vectorSizes(primitives, scale) {
  const needs = new Map();
  const visit = (primitive) => {
    if (primitive.kind === 'table' || primitive.kind === 'chart') return primitive.primitives.forEach(visit);
    if (primitive.kind !== 'image' || !primitive.assetId) return;
    const asset = primitive.assetId;
    const previous = needs.get(asset);
    if (primitive.tile) {
      needs.set(asset, { size: previous?.size, tile: true });
      return;
    }
    const visibleX = 1 - fraction(primitive.crop?.left) - fraction(primitive.crop?.right);
    const visibleY = 1 - fraction(primitive.crop?.top) - fraction(primitive.crop?.bottom);
    if (visibleX <= 0 || visibleY <= 0) return;
    const width = (primitive.w * scale) / visibleX;
    const height = (primitive.h * scale) / visibleY;
    const shrink = Math.min(1, maxImageSide / Math.max(width, height));
    needs.set(asset, {
      size: maxSize(previous?.size, {
        width: Math.max(1, Math.min(maxImageSide, Math.ceil(width * shrink))),
        height: Math.max(1, Math.min(maxImageSide, Math.ceil(height * shrink))),
      }),
      tile: previous?.tile ?? false,
    });
  };
  primitives.forEach(visit);
  return needs;
}
function vectorRequestFor(asset, blob, bitmap, intrinsic, need) {
  const tileSize = need?.tile && intrinsic ? cappedVectorSize(intrinsic) : undefined;
  const required = need?.size && tileSize ? maxSize(need.size, tileSize) : (need?.size ?? tileSize);
  if (covers(bitmap, required)) return undefined;
  const size = required && bitmap ? maxSize(bitmap, required) : required;
  return need?.tile ? { asset, blob, size, tile: true } : { asset, blob, size };
}
function maxSize(a, b) {
  return a ? { width: Math.max(a.width, b.width), height: Math.max(a.height, b.height) } : b;
}
function pixelBytes(bitmap) {
  return bitmap.width * bitmap.height * 4;
}
function covers(bitmap, need) {
  if (!bitmap) return false;
  if (!need) return true;
  return bitmap.width >= need.width && bitmap.height >= need.height;
}
function fraction(value) {
  return value === undefined || !Number.isFinite(value) ? 0 : Math.min(Math.max(value, 0), 1);
}
function withoutShadows(frame) {
  const strip = (primitive) => {
    if (primitive.kind === 'shape' || primitive.kind === 'image') {
      const { shadow: _shadow, ...rest } = primitive;
      return rest;
    }
    if (primitive.kind === 'textBox') {
      const { textShadow: _shadow, ...rest } = primitive;
      return rest;
    }
    if (primitive.kind === 'table' || primitive.kind === 'chart')
      return { ...primitive, primitives: primitive.primitives.map(strip) };
    return primitive;
  };
  return { ...frame, primitives: frame.primitives.map(strip) };
}
async function bounded(source) {
  const shrink = maxImageSide / Math.max(source.width, source.height);
  if (shrink >= 1) return source;
  return createImageBitmap(source, {
    resizeWidth: Math.max(1, Math.round(source.width * shrink)),
    resizeHeight: Math.max(1, Math.round(source.height * shrink)),
    resizeQuality: 'high',
  }).then(
    (resized) => {
      source.close();
      return resized;
    },
    () => source,
  );
}
