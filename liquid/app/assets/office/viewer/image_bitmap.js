import { imageSize } from '../../previews/image_size.js';
export async function officeImageBitmap(blob) {
  if (!imageSize(new Uint8Array(await blob.arrayBuffer())))
    throw new Error('This embedded image exceeds the preview pixel limit.');
  return createImageBitmap(blob);
}
