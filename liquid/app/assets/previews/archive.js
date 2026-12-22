'use strict';
const UDIF_TRAILER = 0x6b6f6c79;

const inMemory = (bytes) => ({
  size: bytes.length,
  read: async (offset, length) =>
    offset < 0 || length < 0 || offset + length > bytes.length ? harmed() : bytes.slice(offset, offset + length),
});

const isDiskImage = (bytes) =>
  bytes.length >= SECTOR && viewOf(bytes).getUint32(bytes.length - SECTOR) === UDIF_TRAILER;

function startArchive({ name, bytes, size }, tell) {
  let entries = [];
  let known;
  let asked = 0;
  const awaited = new Map();
  const answer = async (told, work) => {
    try {
      tell({ ...told, ...(await work()) });
    } catch (cause) {
      tell({ ...told, failed: cause.code ?? 'preview-failed' });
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
    return { volume, entries: entries.map(({ path, size, directory, modified, link }) => ({ path, size, directory, modified, link })) };
  });
  return {
    read: (at, password) =>
      answer({ type: 'entry', at }, async () => {
        const word = password ?? known;
        try {
          const content = await entries[at].read(word);
          known = word;
          return { content: toBase64(content) };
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
