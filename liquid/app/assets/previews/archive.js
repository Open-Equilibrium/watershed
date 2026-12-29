'use strict';
const MAX_SHOWN_TEXT = 1024 * 1024;
const ARCHIVE_PICTURE = /\.(png|jpe?g|gif|webp|bmp)$/i;

function startArchive({ name, bytes }, tell) {
  const stage = document.createElement('main');
  document.body.append(stage);
  let address = null;
  let turn = 0;
  let entries = [];
  let known;
  const answer = async (told, work) => {
    try {
      tell({ ...told, ...(await work()) });
    } catch (cause) {
      const code = cause.code ?? 'preview-failed';
      tell({ ...told, failed: code === 'damaged' ? 'archive-entry-damaged' : code });
    }
  };
  answer({ type: 'opened' }, () => {
    entries = readArchive(name, bytes);
    return { entries: entries.map(({ path, size, directory, modified }) => ({ path, size, directory, modified })) };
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
  };
}
