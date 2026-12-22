'use strict';
const MAX_IMAGE_PIXELS = 16777216;

const imageView = (bytes) => new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
const holds = (bytes, mark, at = 0) => [...mark].every((letter, index) => bytes[at + index] === letter.charCodeAt(0));

function turnsSideways(bytes, start, end) {
  if (end - start < 8 || end > bytes.length) return false;
  const little = holds(bytes, 'II', start);
  if (!little && !holds(bytes, 'MM', start)) return false;
  const view = imageView(bytes);
  const table = start + view.getUint32(start + 4, little);
  if (table + 2 > end) return false;
  for (let index = 0; index < view.getUint16(table, little); index++) {
    const entry = table + 2 + index * 12;
    if (entry + 12 > end) return false;
    if (view.getUint16(entry, little) !== 0x112) continue;
    const turn = view.getUint16(entry + 8, little);
    return turn >= 5 && turn <= 8;
  }
  return false;
}

function pngSize(bytes, view) {
  if (bytes.length < 24 || !holds(bytes, '\x89PNG') || !holds(bytes, 'IHDR', 12)) return null;
  const size = [view.getUint32(16), view.getUint32(20)];
  for (let at = 8; at + 8 <= bytes.length; ) {
    const end = at + 12 + view.getUint32(at);
    if (end > bytes.length || holds(bytes, 'IDAT', at + 4)) break;
    if (holds(bytes, 'eXIf', at + 4)) return turnsSideways(bytes, at + 8, end - 4) ? size.reverse() : size;
    at = end;
  }
  return size;
}

function webpSize(bytes, view) {
  if (bytes.length < 30 || !holds(bytes, 'RIFF') || !holds(bytes, 'WEBP', 8)) return null;
  if (holds(bytes, 'VP8 ', 12)) return [view.getUint16(26, true) & 0x3fff, view.getUint16(28, true) & 0x3fff];
  if (holds(bytes, 'VP8L', 12)) {
    const packed = view.getUint32(21, true);
    return [(packed & 0x3fff) + 1, ((packed >>> 14) & 0x3fff) + 1];
  }
  if (!holds(bytes, 'VP8X', 12)) return null;
  const measure = (at) => (bytes[at] | (bytes[at + 1] << 8) | (bytes[at + 2] << 16)) + 1;
  return [measure(24), measure(27)];
}

function jpegSize(bytes, view) {
  if (bytes[0] !== 0xff || bytes[1] !== 0xd8) return null;
  let size = null;
  let turned = null;
  for (let at = 2; at + 9 <= bytes.length && bytes[at] === 0xff; ) {
    const marker = bytes[at + 1];
    if (marker === 0xff) {
      at++;
      continue;
    }
    if (marker === 0xd9 || marker === 0xda) break;
    if (marker === 0x01 || (marker >= 0xd0 && marker <= 0xd7)) {
      at += 2;
      continue;
    }
    const length = view.getUint16(at + 2);
    if (marker >= 0xc0 && marker <= 0xcf && ![0xc4, 0xc8, 0xcc].includes(marker))
      size ??= [view.getUint16(at + 7), view.getUint16(at + 5)];
    if (marker === 0xe1 && turned === null && length >= 16 && holds(bytes, 'Exif', at + 4))
      turned = turnsSideways(bytes, at + 10, at + 2 + length);
    if (length < 2) break;
    at += 2 + length;
  }
  return size && turned ? size.reverse() : size;
}

function bitmapSize(bytes, view) {
  if (bytes.length < 26 || !holds(bytes, 'BM')) return null;
  if (view.getUint32(14, true) === 12) return [view.getUint16(18, true), view.getUint16(20, true)];
  return [view.getInt32(18, true), Math.abs(view.getInt32(22, true))];
}

function imageSize(bytes) {
  const view = imageView(bytes);
  const gif = bytes.length >= 10 && holds(bytes, 'GIF8') ? [view.getUint16(6, true), view.getUint16(8, true)] : null;
  const size = pngSize(bytes, view) ?? gif ?? webpSize(bytes, view) ?? jpegSize(bytes, view) ?? bitmapSize(bytes, view);
  if (!size) return null;
  const [width, height] = size;
  return width > 0 && height > 0 && width <= MAX_IMAGE_PIXELS / height ? { width, height } : null;
}
