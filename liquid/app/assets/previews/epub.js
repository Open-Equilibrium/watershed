'use strict';
const MAX_BOOK_ENTRIES = 8192;
const MAX_CHAPTERS = 4096;
const MAX_MARKUP = 8 * 1024 * 1024;
const MAX_LOOSE_MARKUP = 2 * 1024 * 1024;
const MAX_ELEMENTS = 100000;
const MAX_CHAPTER_ASSETS = 32 * 1024 * 1024;
const MAX_ASSET_COUNT = 2048;
const MAX_STYLE_SHEETS = 256;
const MAX_STYLE_TEXT = 8 * 1024 * 1024;
const MAX_TITLE = 120;
const LINK = 'about:blank#link-';
const OPS = 'http://www.idpf.org/2007/ops';
const XLINK = 'http://www.w3.org/1999/xlink';
const SVG = 'http://www.w3.org/2000/svg';
const XHTML = 'http://www.w3.org/1999/xhtml';
const CSS_LINK =
  /@import\s+(?:url\(\s*)?(?:"([^"]*)"|'([^']*)'|([^\s"')]+))\s*\)?([^;]*);?|url\((?:\s*"([^"]*)"\s*|\s*'([^']*)'\s*|([^"'()]*))\)/gi;
const IDPF_FONT = 'http://www.idpf.org/2008/embedding';
const ADOBE_FONT = 'http://ns.adobe.com/pdf/enc#RC';
const DROPPED = new Set(
  ('script style iframe frame frameset object embed applet base meta link noscript template portal ' +
    'foreignobject annotation annotation-xml animate animatemotion animatetransform set').split(' '),
);
const LOADS = new Set(['src', 'href', 'poster', 'srcset', 'data', 'background', 'action', 'formaction', 'ping',
  'srcdoc', 'manifest', 'longdesc', 'cite', 'codebase', 'classid', 'archive', 'profile', 'imagesrcset', 'target',
  'autoplay', 'autofocus', 'loop', 'contenteditable', 'accesskey', 'tabindex', 'is', 'slot']);
const IMAGE_TYPES = [
  ['image/png', [0x89, 0x50, 0x4e, 0x47]],
  ['image/jpeg', [0xff, 0xd8, 0xff]],
  ['image/gif', [0x47, 0x49, 0x46, 0x38]],
  ['image/webp', [0x52, 0x49, 0x46, 0x46]],
];
const FONT_TYPES = [
  ['font/otf', [0x4f, 0x54, 0x54, 0x4f]],
  ['font/ttf', [0, 1, 0, 0]],
  ['font/ttf', [0x74, 0x72, 0x75, 0x65]],
  ['font/woff', [0x77, 0x4f, 0x46, 0x46]],
  ['font/woff2', [0x77, 0x4f, 0x46, 0x32]],
];
const MEDIA_TYPES = {
  mp3: 'audio/mpeg', m4a: 'audio/mp4', ogg: 'audio/ogg', opus: 'audio/ogg', wav: 'audio/wav',
  mp4: 'video/mp4', m4v: 'video/mp4', webm: 'video/webm', ogv: 'video/ogg',
};

const named = (root, name) => [...root.getElementsByTagNameNS('*', name)];
const words = (value) => (value ?? '').split(/\s+/).filter(Boolean);

function shortTitle(value) {
  const letters = [...(value ?? '').replace(/\s+/g, ' ').trim()];
  return letters.length > MAX_TITLE ? letters.slice(0, MAX_TITLE).join('') : letters.join('') || null;
}

function decoded(bytes) {
  const [first, second] = bytes;
  const label = first === 0xff && second === 0xfe ? 'utf-16le'
    : first === 0xfe && second === 0xff ? 'utf-16be'
    : /^[^>]{0,200}?encoding\s*=\s*["']([\w.-]+)["']/.exec(String.fromCharCode(...bytes.subarray(0, 200)))?.[1] ?? 'utf-8';
  try {
    return new TextDecoder(label).decode(bytes);
  } catch {
    return new TextDecoder().decode(bytes);
  }
}

function parsedXml(text) {
  if (text.length > MAX_MARKUP || /<!ENTITY/i.test(text)) return null;
  const root = new DOMParser().parseFromString(text, 'application/xhtml+xml');
  return named(root, 'parsererror').length > 0 ? null : root;
}

function openBook(bytes, password) {
  const files = new Map(readZip(bytes, MAX_BOOK_ENTRIES, 'office-too-many-entries').filter((entry) => !entry.directory).map((entry) => [entry.path, entry]));
  const obfuscated = new Map();

  const locate = (base, href) => {
    const target = (href ?? '').trim().split(/[?#]/, 1)[0];
    if (target === '' || /^[a-z][\w+.-]*:|^\/\//i.test(target)) return null;
    const folder = target.startsWith('/') ? '' : base.slice(0, base.lastIndexOf('/') + 1);
    const literal = insidePath(folder + target);
    if (files.has(literal)) return literal;
    try {
      const plain = insidePath(folder + decodeURIComponent(target));
      return files.has(plain) ? plain : null;
    } catch {
      return null;
    }
  };
  const load = (path, limit) => {
    return files.get(path).read(password, limit);
  };
  const xml = (path) => (path === null || !files.has(path) ? null : parsedXml(decoded(load(path, MAX_MARKUP))));

  if (files.has('META-INF/license.lcpl')) refuse('epub-drm');
  const encryption = xml('META-INF/encryption.xml');
  for (const sealed of encryption ? named(encryption, 'EncryptedData') : []) {
    const algorithm = named(sealed, 'EncryptionMethod')[0]?.getAttribute('Algorithm');
    if (algorithm !== IDPF_FONT && algorithm !== ADOBE_FONT) refuse('epub-drm');
    const path = locate('', named(sealed, 'CipherReference')[0]?.getAttribute('URI'));
    if (path) obfuscated.set(path, algorithm);
  }
  const container = xml('META-INF/container.xml');
  const packagePath = container && locate('', named(container, 'rootfile')[0]?.getAttribute('full-path'));
  const root = packagePath && xml(packagePath);
  if (!root) refuse('epub-no-package');

  const manifest = new Map(named(root, 'item').map((item) => [item.getAttribute('id'), item]));
  const spine = named(root, 'spine')[0];
  const references = spine ? named(spine, 'itemref') : [];
  if (references.length === 0 || references.length > MAX_CHAPTERS) refuse('epub-chapter-count');
  const layout = named(root, 'meta').find((meta) => meta.getAttribute('property') === 'rendition:layout');
  const allFixed = layout?.textContent.trim() === 'pre-paginated';

  const readable = (id) => {
    const seen = new Set();
    while (id && manifest.has(id) && !seen.has(id)) {
      seen.add(id);
      const item = manifest.get(id);
      const type = item.getAttribute('media-type')?.trim().toLowerCase() ?? '';
      const path = locate(packagePath, item.getAttribute('href'));
      if (path && (/^(application\/xhtml\+xml|text\/html)$/.test(type) || /^image\/(svg\+xml|png|jpe?g|gif|webp)$/.test(type)))
        return { path, type, overlay: item.getAttribute('media-overlay') };
      id = item.getAttribute('fallback');
    }
    return null;
  };
  const chapters = references.flatMap((reference) => {
    const source = readable(reference.getAttribute('idref'));
    if (!source) return [];
    const properties = words(reference.getAttribute('properties'));
    return [{
      ...source,
      title: null,
      linear: reference.getAttribute('linear') !== 'no',
      fixed: !properties.includes('rendition:layout-reflowable') &&
        (allFixed || properties.includes('rendition:layout-pre-paginated')),
    }];
  });
  if (chapters.length === 0) refuse('epub-no-chapters');
  const positions = new Map();
  chapters.forEach(({ path }, index) => positions.has(path) || positions.set(path, index));

  const resolve = (base, href) => {
    const [target, fragment] = (href ?? '').trim().split(/#(.*)/s);
    const path = target === '' ? base : locate(base, target);
    const index = path === null ? undefined : positions.get(path);
    if (index === undefined) return null;
    let anchor = fragment || null;
    try {
      anchor = anchor && decodeURIComponent(anchor);
    } catch {
      anchor = fragment;
    }
    return { index, anchor };
  };

  const contents = new Map();
  const list = (base, href, label) => {
    const place = resolve(base, href);
    const title = shortTitle(label);
    if (!place || !title || (place.anchor?.length ?? 0) > MAX_PATH) return;
    const key = `${place.index}:${place.anchor ?? ''}`;
    if (contents.size < MAX_CHAPTERS && !contents.has(key)) contents.set(key, { ...place, title });
    chapters[place.index].title ??= title;
  };
  const navigation = [...manifest.values()].find((item) => words(item.getAttribute('properties')).includes('nav'));
  const navPath = navigation && locate(packagePath, navigation.getAttribute('href'));
  const nav = navPath && xml(navPath);
  const toc = nav && named(nav, 'nav').find((part) => words(part.getAttributeNS(OPS, 'type')).includes('toc'));
  for (const link of toc ? named(toc, 'a') : [])
    list(navPath, link.getAttribute('href'), link.getAttribute('aria-label') || link.textContent || link.getAttribute('title'));
  if (contents.size === 0) {
    const old = manifest.get(spine.getAttribute('toc'));
    const path = old && locate(packagePath, old.getAttribute('href'));
    const ncx = path && xml(path);
    for (const point of ncx ? named(ncx, 'navPoint') : []) {
      const child = (name) => [...point.children].find((part) => part.localName === name);
      list(path, child('content')?.getAttribute('src'), child('navLabel')?.textContent);
    }
  }

  const unique = root.documentElement.getAttribute('unique-identifier');
  const identity = (named(root, 'identifier').find((item) => item.getAttribute('id') === unique)?.textContent ?? '')
    .replace(/[\t\n\r ]/g, '');
  const reveal = (path, content) => {
    const algorithm = obfuscated.get(path);
    if (!algorithm) return content;
    const digits = identity.replace(/^urn:uuid:/i, '').replaceAll('-', '');
    if (algorithm === ADOBE_FONT && !/^[\da-f]{32}$/i.test(digits)) return content;
    const key = algorithm === IDPF_FONT ? sha1(new TextEncoder().encode(identity))
      : Uint8Array.from(digits.match(/../g), (pair) => Number.parseInt(pair, 16));
    const plain = content.slice();
    const covered = Math.min(plain.length, algorithm === IDPF_FONT ? 1040 : 1024);
    for (let at = 0; at < covered; at++) plain[at] ^= key[at % key.length];
    return plain;
  };

  const chapter = (index) => {
    const { path, type, fixed, overlay } = chapters[index];
    const made = new Map();
    const urls = [];
    let spent = 0;
    let sheets = 0;
    let styleText = 0;

    const taken = (target, most) => {
      const { size } = files.get(target);
      if (made.size > MAX_ASSET_COUNT || size > Math.min(most, MAX_CHAPTER_ASSETS - spent)) return null;
      spent += size;
      try {
        return load(target, size);
      } catch {
        return null;
      }
    };
    const stored = (content, type) => {
      const url = URL.createObjectURL(new Blob([content], { type }));
      urls.push(url);
      return url;
    };
    const asset = (target, typeOf) => {
      if (target === null) return null;
      if (made.has(target)) return made.get(target);
      made.set(target, null);
      const read = taken(target, MAX_CHAPTER_ASSETS);
      const content = read && reveal(target, read);
      const found = content && typeOf(content, target);
      if (!found) return null;
      const url = stored(content, found);
      made.set(target, url);
      return url;
    };
    const signed = (types) => (content) =>
      types.find(([, signature]) => signature.every((byte, at) => content[at] === byte))?.[0] ?? null;
    const imageType = (content, target) => {
      const type = signed(IMAGE_TYPES)(content);
      return type ? imageSize(content) && type : /\.svgz?$/i.test(target) ? 'image/svg+xml' : null;
    };
    const mediaType = (content, target) => MEDIA_TYPES[target.slice(target.lastIndexOf('.') + 1).toLowerCase()] ?? null;
    const embedded = (value, kinds) => (new RegExp(`^data:(${kinds})[/;,]`, 'i').test(value.trim()) ? value.trim() : null);
    const pictured = (value) => {
      const content = /^data:image\/(?:png|jpe?g|gif|webp)[^,]*;base64,(.*)$/is.exec(value)?.[1];
      try {
        return content === undefined || imageSize(fromBase64(content.replace(/\s/g, ''))) ? value : null;
      } catch {
        return null;
      }
    };
    const image = (base, href) => {
      const own = embedded(href, 'image');
      return own ? pictured(own) : asset(locate(base, href), imageType);
    };

    const played = (base, href) => {
      const found = asset(locate(base, href), mediaType);
      const part = timePart(href);
      return found && part ? `${found}#${part}` : found;
    };
    const subtitles = (target) => {
      if (target === null) return null;
      const key = `captions:${target}`;
      if (!made.has(key)) {
        made.set(key, null);
        const read = taken(target, MAX_MARKUP);
        if (!read) return null;
        const text = decoded(read);
        const document = /^\s*WEBVTT/.test(text) ? null : parsedXml(text);
        const captions = document ? captionsOf(document.documentElement) : text;
        made.set(key, /^\s*WEBVTT/.test(captions) ? stored(captions, 'text/vtt') : null);
      }
      return made.get(key);
    };
    const labelled = (node) =>
      node.getAttribute('title')?.trim() || node.getAttribute('aria-label')?.trim() ||
      (node.localName.toLowerCase() === 'video' ? 'Video preview' : 'Audio preview');
    const narration = () => {
      const item = manifest.get(overlay);
      const from = item?.getAttribute('media-type') === 'application/smil+xml' ? locate(packagePath, item.getAttribute('href')) : null;
      const spoken = from && xml(from);
      return (spoken ? named(spoken, 'par') : []).slice(0, MAX_CUES).flatMap((part) => {
        const [text, audio] = ['text', 'audio'].map((name) => [...part.children].find((child) => child.localName === name));
        const place = text && resolve(from, text.getAttribute('src'));
        const begin = mediaTime(audio?.getAttribute('clipBegin') ?? '0');
        const end = audio?.hasAttribute('clipEnd') ? mediaTime(audio.getAttribute('clipEnd')) : null;
        if (place?.index !== index || !audio || begin === null || (end !== null && end <= begin)) return [];
        const src = asset(locate(from, audio.getAttribute('src')), mediaType);
        return src ? [{ src, begin, end, anchor: place.anchor }] : [];
      });
    };

    const sheet = (target, within = []) => {
      if (target === null || within.includes(target) || ++sheets > MAX_STYLE_SHEETS) return '';
      const { size } = files.get(target);
      if (size > MAX_STYLE_TEXT - styleText) return '';
      styleText += size;
      try {
        return css(decoded(load(target, size)), target, [...within, target]);
      } catch {
        return '';
      }
    };
    const linkedPart = (base, written) => {
      const href = written.replace(/\\(.)/g, '$1');
      if (href.startsWith('#')) return `url("${href.replaceAll('"', '%22')}")`;
      const found = embedded(href, 'image|font|application') ??
        asset(locate(base, href), (content, target) => signed(FONT_TYPES)(content) ?? imageType(content, target));
      return `url("${found ? found.replaceAll('"', '%22') : 'data:,'}")`;
    };
    const css = (text, base, within = null) =>
      text
        .replace(/\/\*[\s\S]*?(?:\*\/|$)/g, ' ')
        .replace(CSS_LINK, (_, double, single, bare, condition, url, quoted, plain) => {
          if (condition === undefined) return linkedPart(base, url ?? quoted ?? plain.trim());
          const inner = within ? sheet(locate(base, double ?? single ?? bare), within) : '';
          return inner === '' || condition.trim() === '' ? inner : `@media ${condition}{${inner}}`;
        });

    const actions = [];
    const act = (target, action) => target.setAttribute('href', `${LINK}${actions.push(action) - 1}`);
    const clean = (source, target) => {
      const attributes = [...source.attributes].filter(({ name, localName }) =>
        !/^on/i.test(localName) && !LOADS.has(localName.toLowerCase()) && !name.startsWith('xmlns'));
      for (const { namespaceURI, name, localName, value } of attributes) {
        if (localName === 'style') target.setAttribute('style', css(value, path));
        else if (/url\(/i.test(value)) target.setAttributeNS(namespaceURI, name, css(value, path));
        else target.setAttributeNS(namespaceURI, name, value);
      }
      const href = source.getAttribute('href') ?? source.getAttributeNS(XLINK, 'href');
      const kind = source.localName.toLowerCase();
      if (kind === 'a' && href !== null) {
        const place = resolve(path, href);
        if (place) act(target, { place });
        else if (/^(https?:|mailto:)/i.test(href.trim())) act(target, { external: href.trim() });
      } else if (source.namespaceURI === SVG && href !== null) {
        const found = href.startsWith('#') ? href : kind === 'image' || kind === 'feimage' ? image(path, href) : null;
        if (found) target.setAttribute('href', found);
      } else if (kind === 'img') {
        const found = image(path, source.getAttribute('src') ?? '');
        if (found) target.setAttribute('src', found);
      } else if (kind === 'audio' || kind === 'video') {
        const sources = [source, ...source.querySelectorAll('source')]
          .map((part) => part.getAttribute('src') ?? '')
          .map((from) => played(path, from))
          .filter(Boolean);
        if (sources.length > 0)
          act(target, {
            kind,
            sources,
            title: labelled(source),
            poster: image(path, source.getAttribute('poster') ?? ''),
            muted: source.hasAttribute('muted'),
            loop: source.hasAttribute('loop'),
            tracks: [...source.querySelectorAll('track')].flatMap((track) => {
              const captions = subtitles(locate(path, track.getAttribute('src')));
              return captions
                ? [{ src: captions, kind: track.getAttribute('kind') ?? 'subtitles', srclang: track.getAttribute('srclang') ?? '',
                    label: track.getAttribute('label') ?? '', default: track.hasAttribute('default') }]
                : [];
            }),
          });
      }
    };
    const copy = (source, into, document) => {
      for (const node of source.childNodes) {
        if (node.nodeType === Node.TEXT_NODE || node.nodeType === Node.CDATA_SECTION_NODE) {
          into.append(document.createTextNode(node.data));
          continue;
        }
        if (node.nodeType !== Node.ELEMENT_NODE || DROPPED.has(node.localName.toLowerCase())) continue;
        const plays = /^(audio|video)$/i.test(node.localName);
        const target = plays ? document.createElement('a')
          : document.createElementNS(node.namespaceURI ?? XHTML, node.localName);
        clean(node, target);
        if (plays) target.textContent = labelled(node);
        else copy(node, target, document);
        into.append(target);
      }
    };
    const size = (width, height) =>
      width >= 1 && height >= 1 && width <= 16384 && height <= 16384 ? { width, height } : null;
    const svgSize = (svg) => {
      const pixels = (name) => (/^[\d.]+(px)?$/.test(svg.getAttribute(name) ?? '') ? Number.parseFloat(svg.getAttribute(name)) : 0);
      const [, , width, height] = (svg.getAttribute('viewBox') ?? '').trim().split(/[\s,]+/).map(Number);
      return size(pixels('width'), pixels('height')) ?? size(width, height);
    };

    if (/^image\/(?!svg)/.test(type)) {
      const url = asset(path, imageType);
      if (!url) refuse('epub-no-chapters');
      return { urls, actions, styles: [], styled: false, picture: true, title: null, size: null, narration,
        fill: (document) => document.body.append(Object.assign(document.createElement('img'), { src: url })) };
    }
    const text = decoded(load(path, MAX_MARKUP));
    let source = parsedXml(text);
    if (!source && text.length <= MAX_LOOSE_MARKUP) source = new DOMParser().parseFromString(text, 'text/html');
    if (!source) refuse('xml-invalid');
    if (source.getElementsByTagName('*').length > MAX_ELEMENTS) refuse('xml-too-much-content');
    const styles = [];
    for (const node of source.querySelectorAll('link, style')) {
      const rel = words(node.getAttribute('rel')?.toLowerCase());
      const linked = node.localName === 'link';
      if (linked && (!rel.includes('stylesheet') || rel.includes('alternate'))) continue;
      const from = linked ? locate(path, node.getAttribute('href')) : path;
      if (from === null) continue;
      styles.push({ media: node.getAttribute('media') ?? '', text: linked ? sheet(from) : css(node.textContent, path, [path]) });
    }
    const drawing = source.documentElement.localName === 'svg' ? source.documentElement : null;
    const body = named(source, 'body')[0];
    const viewport = named(source, 'meta').find((meta) => meta.getAttribute('name') === 'viewport')?.getAttribute('content');
    const authored = fixed && viewport
      ? size(Number(/\bwidth\s*=\s*([\d.]+)/i.exec(viewport)?.[1]), Number(/\bheight\s*=\s*([\d.]+)/i.exec(viewport)?.[1]))
      : null;
    const title = shortTitle(named(source, 'title')[0]?.textContent) ?? shortTitle(named(source, 'h1')[0]?.textContent);
    return {
      urls,
      actions,
      styles,
      styled: styles.length > 0,
      picture: drawing !== null,
      title,
      size: drawing ? svgSize(drawing) : authored,
      narration,
      fill: (document) => {
        if (drawing) return copy({ childNodes: [drawing] }, document.body, document);
        for (const [from, into] of [[source.documentElement, document.documentElement], [body, document.body]])
          if (from) clean(from, into);
        copy(body ?? source.documentElement, document.body, document);
      },
    };
  };

  return {
    first: Math.max(0, chapters.findIndex(({ linear }) => linear)),
    rightToLeft: spine.getAttribute('page-progression-direction') === 'rtl',
    chapters,
    contents: [...contents.values()],
    chapter,
  };
}
