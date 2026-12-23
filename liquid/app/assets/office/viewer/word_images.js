import { officeImageBitmap } from './image_bitmap.js';
import { intrinsicTileScale } from './vector_pictures.js';
const mediaToken = /^media:(0|[1-9]\d*)$/u;
const intrinsicPrefix = 'intrinsic:';
export function intrinsicSource(source) {
  return `${intrinsicPrefix}${source}`;
}
const budget = 256 * 1024 * 1024;
export function createBitmapImageResolver(media) {
  const cache = new Map();
  const placeholder = greyBox();
  const drawn = new Set();
  const decode = (source, entry) => {
    const token = mediaToken.test(source);
    const found = token ? media(source) : undefined;
    if (token && !found) return Promise.resolve(placeholder);
    const blob = found
      ? Promise.resolve(new Blob([new Uint8Array(found.bytes)], { type: found.mimeType }))
      : fetch(source).then((response) => response.blob());
    return blob.then((decoded) => {
      if (decoded.type === 'image/svg+xml') {
        entry.vector = {
          blob: decoded,
          failed: false,
          intrinsic: undefined,
          intrinsicSize: undefined,
          intrinsicFailed: false,
        };
        return null;
      }
      return officeImageBitmap(decoded).then(
        (bitmap) => bitmap,
        () => (token ? placeholder : null),
      );
    });
  };
  const resolve = (key) => {
    const intrinsic = key.startsWith(intrinsicPrefix);
    const source = intrinsic ? key.slice(intrinsicPrefix.length) : key;
    if (!mediaToken.test(source) && !source.startsWith('blob:') && !source.startsWith('data:')) return null;
    const cached = cache.get(source);
    if (cached) {
      cache.delete(source);
      cache.set(source, cached);
      if (cached.vector) {
        drawn.add(key);
        const bitmap = intrinsic ? cached.vector.intrinsic : cached.bitmap;
        const failed = intrinsic ? cached.vector.intrinsicFailed : cached.vector.failed;
        return Promise.resolve(bitmap ?? (failed ? placeholder : null));
      }
      return cached.image;
    }
    const entry = { image: Promise.resolve(null), bitmap: undefined, vector: undefined };
    entry.image = decode(source, entry).then((decoded) => {
      if (decoded instanceof ImageBitmap) entry.bitmap = decoded;
      if (entry.vector) drawn.add(key);
      return decoded;
    });
    cache.set(source, entry);
    return entry.image;
  };
  return {
    resolve,
    vectors(sizes) {
      const requests = [...drawn].flatMap((key) => {
        const intrinsic = key.startsWith(intrinsicPrefix);
        const source = intrinsic ? key.slice(intrinsicPrefix.length) : key;
        const entry = cache.get(source);
        const size = sizes.get(source);
        if (!entry?.vector) return [];
        if (intrinsic)
          return entry.vector.intrinsic || entry.vector.intrinsicFailed
            ? []
            : [{ asset: key, blob: entry.vector.blob, size: undefined }];
        if (entry.vector.failed || (entry.bitmap && (!size || covers(entry.bitmap, size)))) return [];
        return [{ asset: source, blob: entry.vector.blob, size }];
      });
      drawn.clear();
      return requests;
    },
    provide(bitmaps) {
      for (const { asset, bitmap, size } of bitmaps) {
        const intrinsic = asset.startsWith(intrinsicPrefix);
        const source = intrinsic ? asset.slice(intrinsicPrefix.length) : asset;
        const entry = cache.get(source);
        if (!entry?.vector) {
          bitmap?.close();
          continue;
        }
        if (!bitmap) {
          if (intrinsic) entry.vector.intrinsicFailed = true;
          else entry.vector.failed = !entry.bitmap;
          continue;
        }
        if (intrinsic) {
          if (entry.vector.intrinsic) {
            bitmap.close();
            continue;
          }
          entry.vector.intrinsic = bitmap;
          entry.vector.intrinsicSize = size;
          continue;
        }
        if (entry.bitmap && covers(entry.bitmap, bitmap)) {
          bitmap.close();
          continue;
        }
        entry.bitmap?.close();
        entry.bitmap = bitmap;
      }
    },
    tileScale(key) {
      const source = key.startsWith(intrinsicPrefix) ? key.slice(intrinsicPrefix.length) : key;
      const vector = cache.get(source)?.vector;
      return intrinsicTileScale(vector?.intrinsicSize, vector?.intrinsic);
    },
    trim() {
      const size = (entry) => bitmapBytes(entry.bitmap) + bitmapBytes(entry.vector?.intrinsic);
      [...cache].reduce(
        (total, [source, entry]) => {
          if (total <= budget || (!entry.bitmap && !entry.vector?.intrinsic)) return total;
          const freed = size(entry);
          entry.bitmap?.close();
          entry.vector?.intrinsic?.close();
          cache.delete(source);
          return total - freed;
        },
        [...cache.values()].reduce((total, entry) => total + size(entry), 0),
      );
    },
  };
}
function bitmapBytes(bitmap) {
  return bitmap ? bitmap.width * bitmap.height * 4 : 0;
}
function covers(bitmap, size) {
  return bitmap.width >= size.width && bitmap.height >= size.height;
}
function greyBox() {
  const canvas = new OffscreenCanvas(1, 1);
  const context = canvas.getContext('2d');
  if (!context) return null;
  context.fillStyle = '#e6e6e6';
  context.fillRect(0, 0, 1, 1);
  return canvas;
}
