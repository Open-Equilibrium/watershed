'use strict';
const UDIF_TRAILER = 0x6b6f6c79;
const MAX_SHOWN_TEXT = 1024 * 1024;
const ARCHIVE_PICTURE = /\.(png|jpe?g|gif|webp|bmp)$/i;

const inMemory = (bytes) => ({
  size: bytes.length,
  read: async (offset, length) =>
    offset < 0 || length < 0 || offset + length > bytes.length ? harmed() : bytes.slice(offset, offset + length),
});

const isDiskImage = (bytes) =>
  bytes.length >= SECTOR && viewOf(bytes).getUint32(bytes.length - SECTOR) === UDIF_TRAILER;

function listing(entries) {
  let letters = 0;
  return entries.map(({ path, size, directory, modified, link }) => {
    letters += path.length + (link?.length ?? 0);
    if (letters > MAX_LISTED) refuse('archive-names-too-long');
    return { path, size, ...(directory && { directory }), ...(modified && { modified }), ...(link && { link }) };
  });
}

function startArchive({ name, bytes, size }, tell) {
  const stage = document.createElement('main');
  document.body.append(stage);
  let address = null;
  let turn = 0;
  let entries = [];
  let known;
  let asked = 0;
  const awaited = new Map();
  const answer = async (told, work) => {
    try {
      tell({ ...told, ...(await work()) });
    } catch (cause) {
      const code = cause.code ?? 'preview-failed';
      tell({ ...told, failed: code === 'damaged' ? 'archive-entry-damaged' : code });
    }
  };
  const fetch = (offset, length) =>
    new Promise((resolve, reject) => {
      const id = asked++;
      awaited.set(id, { resolve, reject });
      tell({ type: 'fetch', id, offset, length });
    });
  answer({ type: 'opened' }, async () => {
    let volume = null;
    if (!bytes || isDiskImage(bytes)) {
      const source = bytes ? inMemory(bytes) : boundedSource(size, fetch);
      ({ volume, entries } = await readDiskImage(source));
    } else entries = readArchive(name, bytes);
    return { volume, entries: listing(entries) };
  });
  const clear = () => {
    stage.replaceChildren();
    if (address) URL.revokeObjectURL(address);
    address = null;
    return ++turn;
  };
  const draw = async (content, mine) => {
    if (!imageSize(content)) refuse('picture-unreadable');
    const src = URL.createObjectURL(new Blob([content]));
    const picture = Object.assign(document.createElement('img'), { src, alt: '' });
    try {
      await picture.decode();
    } catch {
      URL.revokeObjectURL(src);
      refuse('picture-unreadable');
    }
    if (mine !== turn) return URL.revokeObjectURL(src);
    address = src;
    return stage.replaceChildren(picture);
  };
  return {
    clear,
    read: (at, password) =>
      answer({ type: 'entry', at }, async () => {
        const mine = clear();
        const word = password ?? known;
        try {
          const content = await entries[at].read(word);
          known = word;
          if (ARCHIVE_PICTURE.test(entries[at].path)) {
            await draw(content, mine);
            return { picture: true };
          }
          return { content: toBase64(content.subarray(0, MAX_SHOWN_TEXT + 1)) };
        } catch (cause) {
          if (password === null && cause.code === 'password-incorrect') refuse('password-required');
          throw cause;
        }
      }),
    fetched: (id, content) => {
      const { resolve, reject } = awaited.get(id);
      awaited.delete(id);
      if (content === null) reject(new Refusal('file-load-failed'));
      else resolve(fromBase64(content));
    },
  };
}
