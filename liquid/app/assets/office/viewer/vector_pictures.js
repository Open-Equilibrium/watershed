import { measured } from '../../previews/image_size.js';
export const maxImageSide = 2560;
export function cappedVectorSize(natural) {
  const shrink = Math.min(1, maxImageSide / Math.max(natural.width, natural.height));
  return {
    width: Math.max(1, Math.round(natural.width * shrink)),
    height: Math.max(1, Math.round(natural.height * shrink)),
  };
}
function vectorRasterSize(request, natural) {
  if (!natural) return request.size;
  const intrinsic = cappedVectorSize(natural);
  if (!request.size) return intrinsic;
  if (!request.tile) return request.size;
  return {
    width: Math.max(request.size.width, intrinsic.width),
    height: Math.max(request.size.height, intrinsic.height),
  };
}
export function intrinsicTileScale(intrinsic, bitmap) {
  if (
    !intrinsic ||
    !bitmap ||
    intrinsic.width <= 0 ||
    intrinsic.height <= 0 ||
    bitmap.width <= 0 ||
    bitmap.height <= 0 ||
    (intrinsic.width === bitmap.width && intrinsic.height === bitmap.height)
  )
    return undefined;
  return { x: intrinsic.width / bitmap.width, y: intrinsic.height / bitmap.height };
}
export function bitmapBytes(bitmap) {
  return bitmap ? bitmap.width * bitmap.height * 4 : 0;
}
export function covers(bitmap, need) {
  return !!bitmap && (!need || (bitmap.width >= need.width && bitmap.height >= need.height));
}
export async function present(engine, canvas, { bitmap, vectors }, signal, again) {
  canvas.width = bitmap.width;
  canvas.height = bitmap.height;
  canvas.getContext('bitmaprenderer').transferFromImageBitmap(bitmap);
  if (!again || !vectors.length) return;
  const bitmaps = await Promise.all(vectors.map(rasterize));
  if (signal.aborted) return bitmaps.forEach((value) => value.bitmap?.close());
  const transfer = bitmaps.flatMap((value) => value.bitmap ?? []);
  await engine.call('vectors', bitmaps, { transfer, signal });
  if (!signal.aborted) await again();
}
async function rasterize(request) {
  const vector = measured(new Uint8Array(await request.blob.arrayBuffer()));
  if (vector?.type !== 'image/svg+xml') return { asset: request.asset, bitmap: undefined };
  const url = URL.createObjectURL(new Blob([vector.content], { type: vector.type }));
  const image = new Image();
  image.src = url;
  try {
    await image.decode();
    const natural =
      image.naturalWidth > 0 && image.naturalHeight > 0
        ? { width: image.naturalWidth, height: image.naturalHeight }
        : undefined;
    const size = vectorRasterSize(request, natural);
    if (!size) return { asset: request.asset, bitmap: undefined };
    return {
      asset: request.asset,
      bitmap: await createImageBitmap(image, {
        resizeWidth: size.width,
        resizeHeight: size.height,
        resizeQuality: 'high',
      }),
      ...(natural ? { size: natural } : {}),
    };
  } catch {
    return { asset: request.asset, bitmap: undefined };
  } finally {
    URL.revokeObjectURL(url);
  }
}
