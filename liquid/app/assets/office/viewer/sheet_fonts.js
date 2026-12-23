import { drawnFaces, loadFace, sheetFace } from './fonts.js';
export function sheetFonts() {
  const fonts = 'fonts' in self ? self.fonts : undefined;
  const loads = new Map();
  const load = (family, bold, italic) => {
    const key = `${family}\u0000${bold}\u0000${italic}`;
    const existing = loads.get(key);
    if (existing) return existing;
    const face = sheetFace(family, bold, italic);
    const loading =
      face && fonts
        ? loadFace(face)
            .then((bytes) =>
              drawnFaces(face, family, bytes, {
                weight: face.weight === 700 ? '700' : '400',
                style: face.style === 'italic' ? 'italic' : 'normal',
              }),
            )
            .then((drawn) => drawn.forEach((one) => fonts.add(one)))
            .catch(() => undefined)
        : Promise.resolve();
    loads.set(key, loading);
    return loading;
  };
  return (lists) =>
    Promise.all(
      lists.flatMap((list) =>
        list.commands.flatMap((command) => {
          const family =
            command.op === 'text'
              ? (/^"([^"]+)"/.exec(command.fontFamily ?? '')?.[1] ?? command.fontFamily)
              : undefined;
          return command.op === 'text' && family ? [load(family, !!command.bold, !!command.italic)] : [];
        }),
      ),
    );
}
