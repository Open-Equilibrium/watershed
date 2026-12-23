'use strict';
const PAGE_POLICY =
  "default-src 'none'; img-src blob: data:; font-src blob: data:; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'";

function startReader({ bytes, name, look }, tell) {
  const guarded = (work, index) => {
    try {
      return work();
    } catch (cause) {
      tell({ type: 'failed', code: cause.code ?? 'preview-failed', ...(index === undefined ? {} : { index }) });
      return undefined;
    }
  };
  let book = null;
  const stage = document.createElement('main');
  const player = document.createElement('dialog');
  document.body.append(stage, player);
  let shown = null;
  let zoom = 1;
  let night = false;

  const paint = () => {
    const dark = night && shown.plain;
    shown.frame.className = dark ? '' : 'paper';
    shown.frame.contentDocument.documentElement.style.colorScheme = dark ? 'dark' : 'light';
  };
  const dress = ({ dark, ...colors }) => {
    night = dark;
    for (const [part, color] of Object.entries(colors)) document.documentElement.style.setProperty(`--${part}`, color);
    if (shown?.frame.contentDocument?.body) paint();
  };

  const settle = () => {
    if (!shown?.frame.contentDocument) return;
    const { frame, size } = shown;
    if (!size) {
      frame.contentDocument.documentElement.style.setProperty('zoom', String(zoom), 'important');
      return;
    }
    const scale = Math.min(stage.clientWidth / size.width, stage.clientHeight / size.height) * zoom;
    frame.style.cssText = `width:${size.width}px;height:${size.height}px;transform:scale(${scale})`;
    shown.holder.style.cssText = `width:${size.width * scale}px;height:${size.height * scale}px`;
  };
  const jump = (anchor) => {
    const page = shown.frame.contentDocument;
    if (anchor) (page.getElementById(anchor) ?? page.getElementsByName(anchor)[0])?.scrollIntoView();
    else page.defaultView.scrollTo(0, 0);
  };
  const play = ({ kind, sources, title, poster, muted, loop, tracks }) => {
    shown.narrator?.stop();
    const media = document.createElement(kind);
    Object.assign(media, { controls: true, preload: 'metadata', muted, loop });
    media.setAttribute('aria-label', title);
    if (poster) media.poster = poster;
    media.append(
      ...sources.map((src) => Object.assign(document.createElement('source'), { src })),
      ...tracks.map((track) => Object.assign(document.createElement('track'), track)),
    );
    const close = Object.assign(document.createElement('button'), { type: 'button', textContent: 'Close' });
    close.onclick = () => player.close();
    const heading = Object.assign(document.createElement('strong'), { textContent: title });
    const bar = document.createElement('header');
    bar.append(heading, close);
    player.onclose = () => {
      media.pause();
      player.replaceChildren();
    };
    player.replaceChildren(bar, media);
    player.showModal();
  };
  const follow = (number) => {
    const action = shown?.actions[number];
    if (!action) return;
    if (action.sources) play(action);
    else if (action.external) tell({ type: 'link', url: action.external });
    else show(action.place.index, action.place.anchor);
  };

  function show(index, anchor) {
    if (shown?.index === index) {
      jump(anchor);
      tell({ type: 'page', index, anchor, narrated: shown.narrator !== undefined });
      return;
    }
    guarded(() => {
      if (!book.chapters[index]) refuse('epub-no-chapters');
      const chapter = book.chapter(index);
      shown?.urls.forEach((url) => URL.revokeObjectURL(url));
      if (player.open) player.close();
      shown?.narrator?.stop();
      const frame = document.createElement('iframe');
      const holder = document.createElement('div');
      frame.setAttribute('sandbox', 'allow-same-origin');
      frame.title = name;
      holder.className = chapter.size ? 'fixed' : '';
      const layout = !chapter.picture ? ''
        : chapter.size ? 'html,body{width:100%;height:100%;margin:0}body>svg{display:block}'
        : 'body{margin:0;display:grid;place-items:center;min-height:100vh}img,svg{max-width:100vw;max-height:100vh}';
      frame.srcdoc = `<!doctype html><html><head><meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="${PAGE_POLICY}"><style>*,*::before,*::after{animation:none!important;transition:none!important}.liquid-narrated{outline:2px solid #3195ac!important;outline-offset:2px}${layout}</style></head><body></body></html>`;
      frame.onload = () =>
        guarded(() => {
          frame.onload = null;
          if (shown.frame !== frame) return;
          const page = frame.contentDocument;
          for (const { media, text } of chapter.styles) {
            const style = page.createElement('style');
            style.media = media;
            style.textContent = text;
            page.head.append(style);
          }
          chapter.fill(page);
          paint();
          settle();
          jump(anchor);
          const cues = chapter.narration();
          if (cues.length > 0) shown.narrator = narrator(cues, page, tell);
          tell({ type: 'page', index, anchor, title: chapter.title, narrated: cues.length > 0 });
        }, index);
      holder.append(frame);
      shown = { index, frame, holder, urls: chapter.urls, actions: chapter.actions, size: chapter.size, plain: !chapter.styled && !chapter.size };
      stage.replaceChildren(holder);
    }, index);
  }

  function open(password) {
    try {
      book = openBook(bytes, password);
    } catch (cause) {
      if (cause.code !== 'password-required' && cause.code !== 'password-incorrect')
        return tell({ type: 'failed', code: cause.code ?? 'preview-failed' });
      return tell({ type: 'password', incorrect: cause.code === 'password-incorrect' });
    }
    tell({
      type: 'book',
      first: book.first,
      rightToLeft: book.rightToLeft,
      chapters: book.chapters.map(({ title, linear }) => ({ title, linear })),
      contents: book.contents,
    });
    return show(book.first, null);
  }

  dress(look);
  new ResizeObserver(settle).observe(stage);
  open(undefined);
  return {
    open,
    show,
    follow,
    dress,
    narrate: () => shown?.narrator?.toggle(),
    zoom: (value) => {
      zoom = value;
      settle();
    },
  };
}
