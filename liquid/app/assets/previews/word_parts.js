'use strict';
const WORD_LIMITS = {
  bodyBytes: 4 * 1024 * 1024,
  bodyElements: 50_000,
  bodyTags: 1_000_000,
  elementTags: 100_000,
  paragraphText: 128 * 1024,
  styles: 8_192,
  styleBytes: 16 * 1024 * 1024,
  styleUnits: 400_000,
  styleVisits: 131_072,
  stylePropertyVisits: 2_000_000,
  numberingReferences: 20_000,
  numberingBytes: 32 * 1024 * 1024,
  numberingMarkup: 400_000,
  auxiliaryPartBytes: 8 * 1024 * 1024,
  auxiliaryMarkup: 1_000_000,
  expandedBytes: 64 * 1024 * 1024,
  expandedMarkup: 4_000_000,
};
function wordSections(source) {
  const parser = xmlParser();
  const names = [];
  const namespaceScopes = [];
  const sections = [];
  let capture = null;
  let bytes = 0;
  let tags = 0;
  let nextParagraph = false;
  let paragraphSection = false;
  const escape = (value) => value.replaceAll('&', '&amp;').replaceAll('"', '&quot;').replaceAll('<', '&lt;');
  parser.on('opentag', (tag) => {
    names.push(tag.local);
    namespaceScopes.push(tag.ns);
    if (names.length > 64) refuse('word-xml-nesting');
    const body = names.length === 3 && names[1] === 'body';
    if (
      tag.local === 'sectPr' &&
      tag.uri === 'http://schemas.openxmlformats.org/wordprocessingml/2006/main' &&
      (body || (names.length === 5 && names[2] === 'p' && names[3] === 'pPr' && !nextParagraph))
    ) {
      let namespaces = '';
      const scope = Object.assign({}, ...namespaceScopes);
      for (const prefix in scope) {
        const name = prefix ? `xmlns:${prefix}` : 'xmlns';
        if (prefix !== 'xml' && !tag.attributes[name]) namespaces += ` ${name}="${escape(scope[prefix])}"`;
      }
      const start = source.lastIndexOf('<', parser.position - 1);
      if (start < 0) refuse('word-section-markup');
      capture = {
        start,
        insert: parser.position - (tag.isSelfClosing ? 2 : 1),
        namespaces,
        body,
        depth: names.length,
      };
    }
    if (capture && ++tags > 2_000) refuse('word-limited-section-markup');
  });
  parser.on('closetag', (tag) => {
    if (capture && tag.local === 'sectPr' && names.length === capture.depth) {
      const xml =
        source.slice(capture.start, capture.insert) +
        capture.namespaces +
        source.slice(capture.insert, parser.position);
      bytes += xml.length;
      if (bytes > 128 * 1024) refuse('word-limited-section-markup');
      sections.push({ end: parser.position, xml, body: capture.body });
      paragraphSection = !capture.body;
      if (!capture.body && parser.position > 4 * 1024 * 1024) nextParagraph = true;
      capture = null;
    }
    if (names.length === 3 && tag.local === 'p' && paragraphSection) {
      sections[sections.length - 1].end = parser.position;
      paragraphSection = false;
    }
    names.pop();
    namespaceScopes.pop();
  });
  parser.write(source).close();
  return sections;
}

function wordDocuments(xml, incomplete, sections) {
  const parser = xmlParser();
  const names = [];
  const batches = [];
  let prefix = '';
  let suffix = '';
  let boundary = 0;
  let batchStart = 0;
  let tags = 0;
  let elementTags = 0;
  let batchTags = 0;
  let elements = 0;
  const paragraphText = [];
  let inText = false;
  let truncated = incomplete;
  const limit = Symbol('limit');
  const countText = (text) => {
    if (!inText || paragraphText.length === 0) return;
    const length = paragraphText.at(-1) + text.length;
    if (length > WORD_LIMITS.paragraphText) throw limit;
    paragraphText[paragraphText.length - 1] = length;
  };
  parser.on('text', countText);
  parser.on('cdata', countText);
  parser.on('opentag', (tag) => {
    names.push(tag.name);
    if (prefix && tag.local === 'p') paragraphText.push(0);
    if (tag.local === 't') inText = true;
    if (names.length === 2 && tag.local === 'body') {
      prefix = xml.slice(0, parser.position).replace(/\/>$/, '>');
      suffix = `</${tag.name}></${names[0]}>`;
      boundary = batchStart = parser.position;
    } else if (prefix && names.length > 2) {
      if (names.length === 3 && ++elements > WORD_LIMITS.bodyElements) throw limit;
      tags++;
      elementTags++;
      batchTags++;
      if (tags > WORD_LIMITS.bodyTags || elementTags > WORD_LIMITS.elementTags) throw limit;
    }
    if (names.length > 64) throw limit;
  });
  parser.on('closetag', (tag) => {
    if (prefix && tag.local === 'p') paragraphText.pop();
    if (tag.local === 't') inText = false;
    if (prefix && names.length === 3 && tag.local !== 'sectPr') {
      if (parser.position - prefix.length > WORD_LIMITS.bodyBytes) throw limit;
      boundary = parser.position;
      elementTags = 0;
      if (batchTags >= 500) {
        batches.push({ content: xml.slice(batchStart, boundary), end: boundary });
        batchStart = boundary;
        batchTags = 0;
      }
    }
    names.pop();
  });
  try {
    parser.write(xml);
    if (!incomplete) parser.close();
  } catch (cause) {
    if (cause !== limit) throw cause;
    truncated = true;
  }
  if (!prefix) refuse('word-no-body');
  if (boundary > batchStart || batches.length === 0)
    batches.push({ content: xml.slice(batchStart, boundary), end: boundary });
  const documents = [];
  let length = 0;
  let markup = 0;
  for (const batch of batches) {
    const section = sections.find((section) => section.body || section.end >= batch.end);
    const document = prefix + batch.content + (section?.xml ?? '') + suffix;
    length += batch.content.length;
    markup += batch.content.match(/<(?![!?/])/g)?.length ?? 0;
    if (length > WORD_LIMITS.bodyBytes || markup > WORD_LIMITS.bodyTags) {
      truncated = true;
      break;
    }
    documents.push(document);
  }
  if (documents.length === 0) refuse('word-section-markup');
  return { documents, truncated };
}
const WORD_RELATIONSHIP = 'http://schemas.openxmlformats.org/officeDocument/2006/relationships/';
const WORD_EXPANDED_PARTS = new Set(['footnotes', 'endnotes', 'comments', 'header', 'footer']);
const WORD_DISABLED_PARTS = new Set(['commentsExtended', 'fontTable', 'aFChunk']);
const WORD_BINARY_PARTS = new Set([
  'image',
  'font',
  'thumbnail',
  'audio',
  'video',
  'oleObject',
  'package',
  'printerSettings',
  'vbaProject',
  'origin',
  'certificate',
  'core-properties',
  'extended-properties',
  'custom-properties',
  'signature',
]);
function isExternalWordTarget(targetMode, target) {
  return targetMode.toLowerCase() === 'external' || /^(?:[a-z][a-z\d+.-]*:|\/\/|\\\\)/i.test(target.trim());
}
function resolveWordTarget(folder, target) {
  if (!target || target.includes('\0') || (target.charCodeAt(0) < 128 && target[1] === ':')) return '';
  const normalized = target.replaceAll('\\', '/');
  const segments = normalized.startsWith('/') ? [] : folder.split('/').filter(Boolean);
  for (const segment of normalized.split('/')) {
    if (/^(?:\.|%2e){2}$/i.test(segment)) {
      if (segments.length === 0) return '';
      segments.pop();
    } else if (segment && segment !== '.') {
      segments.push(segment);
    }
  }
  return segments.join('/');
}
function omitXmlRanges(xml, ranges) {
  let kept = '';
  let offset = 0;
  for (const { start, end } of ranges) {
    kept += xml.slice(offset, start);
    offset = end;
  }
  return kept + xml.slice(offset);
}
function wordPartTypes() {
  const defaults = new Map();
  const overrides = new Map();
  const xmlParts = new Set([
    'word/document.xml',
    'docProps/app.xml',
    'docProps/core.xml',
    'docProps/custom.xml',
  ]);
  const roles = new Map();
  const relationships = new Map();
  return {
    roles,
    relationships,
    svg(path) {
      if (path === '[Content_Types].xml' || path.endsWith('.rels')) return false;
      const extension = path.split('.').at(-1)?.toLowerCase() ?? '';
      return /^image\/svg\+xml$/i.test(overrides.get(path) ?? defaults.get(extension) ?? '');
    },
    binary(path) {
      const extension = path.split('.').at(-1)?.toLowerCase() ?? '';
      const type = overrides.get(path) ?? defaults.get(extension) ?? '';
      if (
        path === '[Content_Types].xml' ||
        extension === 'rels' ||
        extension === 'xml' ||
        xmlParts.has(path) ||
        /(?:\+xml|\/xml)$/i.test(type)
      )
        return false;
      return (
        [...(roles.get(path) ?? [])].some((role) => WORD_BINARY_PARTS.has(role)) ||
        /^(?:image|audio|video|font)[/]/i.test(type) ||
        /^(?:png|jpe?g|gif|webp|bmp|tiff?|ico|bin|sigs|cer|ttf|otf|odttf|woff2?)$/.test(extension) ||
        type === 'application/octet-stream' ||
        type === 'application/vnd.openxmlformats-package.digital-signature-origin'
      );
    },
    metadata(path, xml) {
      const parser = xmlParser();
      const removed = [];
      let start = -1;
      const isRels = path.endsWith('.rels');
      const folder = !isRels || path === '_rels/.rels' ? '' : path.replace(/_rels\/[^/]+\.rels$/, '');
      const owner = !isRels || path === '_rels/.rels' ? '' : path.replace(/_rels\/([^/]+)\.rels$/, '$1');
      parser.on('opentag', (tag) => {
        const attr = (name) => tag.attributes[name]?.value ?? '';
        if (path === '[Content_Types].xml') {
          if (tag.local === 'Default') defaults.set(attr('Extension').toLowerCase(), attr('ContentType'));
          if (tag.local === 'Override')
            overrides.set(attr('PartName').replace(/^\//, ''), attr('ContentType'));
        }
        if (tag.local !== 'Relationship' || !isRels) return;
        const type = attr('Type');
        const role = type.slice(type.lastIndexOf('/') + 1);
        const rawTarget = attr('Target');
        const external = isExternalWordTarget(attr('TargetMode'), rawTarget);
        const target = external ? '' : resolveWordTarget(folder, rawTarget);
        if (target) {
          if (
            !WORD_BINARY_PARTS.has(role) &&
            role !== 'hyperlink' &&
            (type.startsWith(WORD_RELATIONSHIP) || role === 'core-properties' || role === 'signature')
          )
            xmlParts.add(target);
          const types = roles.get(target) ?? new Set();
          types.add(role);
          roles.set(target, types);
          const refs = relationships.get(owner) ?? new Map();
          if (!refs.has(attr('Id'))) refs.set(attr('Id'), target);
          relationships.set(owner, refs);
          if (target === 'word/document.xml' && role !== 'officeDocument')
            refuse('word-limited-aliased-part');
        }
        if (!external && type === WORD_RELATIONSHIP + 'officeDocument' && target !== 'word/document.xml')
          refuse('word-limited-relationship');
        if (
          (external && !(role === 'hyperlink' && externalUrl(rawTarget))) ||
          WORD_DISABLED_PARTS.has(role)
        ) {
          start = xml.lastIndexOf('<', parser.position - 1);
        }
      });
      parser.on('closetag', (tag) => {
        if (tag.local === 'Relationship' && start >= 0) {
          removed.push({ start, end: parser.position });
          start = -1;
        }
      });
      parser.write(xml).close();
      xml = omitXmlRanges(xml, removed);
      return xml;
    },
  };
}
function wordXmlCost(xml, roles) {
  const parser = xmlParser();
  let depth = 0;
  let markup = 0;
  const limit = Symbol('limit');
  const exceeded = {
    bytes: Infinity,
    markup: Infinity,
    pictures: [],
  };
  let styleCount = 0;
  let ownUnits = 0;
  const styles = new Map();
  let style = null;
  const names = [];
  const definitions = new Map();
  const references = [];
  let definition = null;
  let reference = null;
  const pictures = [];
  let picture = null;
  parser.on('opentag', (tag) => {
    if (++depth > 64) refuse('word-limited-xml-nesting');
    markup++;
    const attr = (name) => Object.values(tag.attributes).find((a) => a.local === name)?.value ?? '';
    names.push(tag.local === 'tblStylePr' ? `${tag.local}:${attr('type')}` : tag.local);
    if (roles?.has('styles') && (tag.local === 'style' || tag.local === 'docDefaults')) {
      if (++styleCount > WORD_LIMITS.styles || attr('styleId').length > 256) throw limit;
      style = { id: attr('styleId'), properties: new Map(), base: '', linked: '' };
    }
    if (style) {
      if (tag.local === 'basedOn') style.base = attr('val');
      else if (tag.local === 'link') style.linked = attr('val');
      else if (names.length > 2 && tag.local !== 'name') {
        const key = names.slice(2).join('/');
        const size = new TextEncoder().encode(
          xml.slice(xml.lastIndexOf('<', parser.position - 1), parser.position),
        ).length;
        if (++ownUnits > WORD_LIMITS.styleUnits) throw limit;
        style.properties.set(key, size);
      }
    }
    if (roles?.has('numbering')) {
      if (tag.local === 'abstractNum')
        definition = {
          id: attr('abstractNumId'),
          start: xml.lastIndexOf('<', parser.position - 1),
          markup: markup - 1,
        };
      if (tag.local === 'num') {
        if (references.length >= WORD_LIMITS.numberingReferences) throw limit;
        reference = { id: '', selector: attr('numId').length + 32 };
        references.push(reference);
      }
      if (tag.local === 'abstractNumId' && reference) reference.id = attr('val');
    }
    if (!picture && (tag.local === 'numPicBullet' || tag.local === 'lvlPicBulletId'))
      picture = { start: xml.lastIndexOf('<', parser.position - 1), depth };
  });
  parser.on('closetag', (tag) => {
    if (picture?.depth === depth) {
      pictures.push({ start: picture.start, end: parser.position });
      picture = null;
    }
    if (definition && tag.local === 'abstractNum') {
      const previous = definitions.get(definition.id);
      definitions.set(definition.id, {
        bytes:
          (previous?.bytes ?? 0) +
          new TextEncoder().encode(xml.slice(definition.start, parser.position)).length,
        markup: (previous?.markup ?? 0) + markup - definition.markup,
      });
      definition = null;
    }
    if (tag.local === 'num') reference = null;
    if (style && (tag.local === 'style' || tag.local === 'docDefaults')) {
      styles.set(style.id, style);
      style = null;
    }
    names.pop();
    depth--;
  });
  try {
    parser.write(xml).close();
  } catch (cause) {
    if (cause !== limit) throw cause;
    return exceeded;
  }
  const rawBytes = new TextEncoder().encode(xml).length;
  if (roles?.has('styles')) {
    const resolved = new Map();
    for (const [id, style] of styles) resolved.set(id, { properties: style.properties, depth: 1 });
    for (const [id, style] of styles) {
      const parent = style.base ? resolved.get(style.base) : undefined;
      if (parent && parent.depth >= 32) return exceeded;
      resolved.set(id, { properties: style.properties, parent, depth: (parent?.depth ?? 0) + 1 });
    }
    let bytes = 0;
    let expandedMarkup = 0;
    let visited = 0;
    let propertyVisits = 0;
    for (const [id, style] of styles) {
      for (const root of [resolved.get(id), style.linked ? resolved.get(style.linked) : undefined]) {
        const seen = new Set();
        for (let node = root; node; node = node.parent) {
          if (++visited > WORD_LIMITS.styleVisits) return exceeded;
          for (const [key, size] of node.properties) {
            if (++propertyVisits > WORD_LIMITS.stylePropertyVisits) return exceeded;
            if (seen.has(key)) continue;
            const copies = id ? 1 : 2;
            bytes += (size * 2 + id.length + 32) * copies;
            expandedMarkup += copies;
            if (bytes > WORD_LIMITS.styleBytes || expandedMarkup > WORD_LIMITS.styleUnits) return exceeded;
            seen.add(key);
          }
        }
      }
    }
    return { bytes, markup: expandedMarkup, pictures };
  }
  let bytes = rawBytes;
  if (roles?.has('numbering')) {
    for (const ref of references) {
      const cost = definitions.get(ref.id);
      if (!cost) continue;
      bytes += cost.bytes * 2 + cost.markup * ref.selector;
      markup += cost.markup;
      if (bytes > WORD_LIMITS.numberingBytes || markup > WORD_LIMITS.numberingMarkup) return exceeded;
    }
  }
  return { bytes, markup, pictures };
}
function wordExpansion(archive, parts, mediaSizes, auxiliaryCosts, documents) {
  const empty = () => ({ bytes: 0, markup: 0, media: 0, images: new Set() });
  const nodes = new Map();
  const optional = new Set();
  const noteParts = new Map();
  for (const [path, roles] of parts.roles) {
    if (![...roles].some((role) => WORD_EXPANDED_PARTS.has(role))) continue;
    const xml = partText(archive, path);
    if (!xml) continue;
    optional.add(path);
    if (roles.has('header') || roles.has('footer')) nodes.set(path, { xml, path });
    for (const role of ['footnotes', 'endnotes', 'comments']) {
      if (!roles.has(role)) continue;
      noteParts.set(role.slice(0, -1), path);
      const parser = xmlParser();
      let start = 0;
      let id = '';
      let depth = 0;
      let prefix = '';
      let suffix = '';
      parser.on('opentag', (tag) => {
        if (++depth === 1) {
          prefix = xml.slice(0, parser.position);
          suffix = `</${tag.name}>`;
        }
        if (tag.local !== role.slice(0, -1)) return;
        start = xml.lastIndexOf('<', parser.position - 1);
        id = Object.values(tag.attributes).find((attr) => attr.local === 'id')?.value ?? '';
      });
      parser.on('closetag', (tag) => {
        if (tag.local === role.slice(0, -1))
          nodes.set(`${path}#${id}`, {
            xml: prefix + xml.slice(start, parser.position) + suffix,
            path,
          });
        depth--;
      });
      parser.write(xml).close();
    }
  }
  const used = new Set();
  const memo = new Map();
  let expandedXmlBytes = 0;
  const scan = (xml, path, chain, pages = 1, expand = true) => {
    const cost = empty();
    const refs = new Map();
    const headers = new Set();
    const parser = xmlParser();
    const add = (key) => refs.set(key, (refs.get(key) ?? 0) + 1);
    parser.on('opentag', (tag) => {
      const attr = (name) => Object.values(tag.attributes).find((a) => a.local === name)?.value ?? '';
      const note = /^(footnote|endnote|comment)Reference$/.exec(tag.local)?.[1];
      if (note && noteParts.has(note)) add(`${noteParts.get(note)}#${attr('id')}`);
      if (tag.local === 'headerReference' || tag.local === 'footerReference') {
        const target = parts.relationships.get(path)?.get(attr('id'));
        if (target) headers.add(target);
      }
      if (tag.local === 'altChunk') cost.bytes = Infinity;
      if (tag.local !== 'blip' && tag.local !== 'imagedata') return;
      const relId =
        attr('embed') ||
        Object.values(tag.attributes).find(
          (a) => a.local === 'id' && a.uri === WORD_RELATIONSHIP.slice(0, -1),
        )?.value;
      const target = parts.relationships.get(path)?.get(relId ?? '');
      if (target) {
        cost.media += mediaSizes.get(target) ?? OFFICE_BYTES + 1;
        cost.images.add(target);
      }
    });
    parser.write(xml).close();
    for (const header of headers) refs.set(header, pages);
    if (!expand) return cost;
    for (const [key, copies] of refs) {
      const node = nodes.get(key);
      if (!node) continue;
      used.add(node.path);
      if (chain.has(key) || chain.size >= 64) {
        cost.bytes = Infinity;
        break;
      }
      let expanded = memo.get(key);
      if (!expanded) {
        expandedXmlBytes += node.xml.length * 2;
        if (expandedXmlBytes > WORD_LIMITS.expandedBytes) {
          cost.bytes = Infinity;
          break;
        }
        const own = wordXmlCost(node.xml, undefined);
        expanded = scan(node.xml, node.path, new Set([...chain, key]));
        expanded.bytes += own.bytes;
        expanded.markup += own.markup;
        memo.set(key, expanded);
      }
      cost.bytes += expanded.bytes * copies;
      cost.markup += expanded.markup * copies;
      cost.media += expanded.media * copies;
      for (const image of expanded.images) cost.images.add(image);
    }
    return cost;
  };
  const costs = new Map();
  let bytes = 0;
  let markup = 0;
  let media = 0;
  let stylePageBreaks = false;
  for (const [path, roles] of parts.roles)
    if (
      roles.has('styles') &&
      /<(?:\w+:)?pageBreakBefore\b/.test(partText(archive, path))
    )
      stylePageBreaks = true;
  for (const document of documents) {
    const pages = Math.max(
      1,
      document.match(stylePageBreaks ? /<(?:\w+:)?p\b/g : /<(?:\w+:)?(?:br|pageBreakBefore|sectPr)\b/g)
        ?.length ?? 0,
    );
    const expanded = scan(document, 'word/document.xml', new Set(), pages);
    const body = wordXmlCost(document, undefined);
    bytes += body.bytes + expanded.bytes;
    markup += body.markup + expanded.markup;
    media += expanded.media;
    costs.set(document, expanded);
  }
  for (const [path, cost] of auxiliaryCosts) {
    if (optional.has(path) && !used.has(path)) continue;
    bytes += cost.bytes;
    markup += cost.markup;
  }
  const overBudget =
    bytes > WORD_LIMITS.expandedBytes ||
    markup > WORD_LIMITS.expandedMarkup ||
    media > OFFICE_BYTES;
  const truncated = (used.size > 0 && overBudget) || bytes === Infinity;
  const omitted = new Set([...optional].filter((path) => truncated || !used.has(path)));
  for (const path of omitted) archive.delete(path);
  if (truncated)
    for (const document of documents)
      costs.set(document, scan(document, 'word/document.xml', new Set(), 1, false));
  for (const [owner, refs] of parts.relationships) {
    const ids = new Set([...refs].filter(([, path]) => omitted.has(path)).map(([id]) => id));
    if (ids.size === 0) continue;
    const relPath = owner ? owner.replace(/([^/]+)$/, '_rels/$1.rels') : '_rels/.rels';
    let xml = partText(archive, relPath);
    if (!xml) continue;
    const removed = [];
    const parser = xmlParser();
    let start = -1;
    parser.on('opentag', (tag) => {
      if (tag.local === 'Relationship' && ids.has(tag.attributes.Id?.value ?? ''))
        start = xml.lastIndexOf('<', parser.position - 1);
    });
    parser.on('closetag', (tag) => {
      if (tag.local === 'Relationship' && start >= 0) {
        removed.push({ start, end: parser.position });
        start = -1;
      }
    });
    parser.write(xml).close();
    xml = omitXmlRanges(xml, removed);
    archive.set(relPath, xml);
  }
  return { costs, truncated, omitted };
}
function joinWordBatches(documents) {
  let prefix = '';
  let suffix = '';
  let section = '';
  const bodies = [];
  for (const xml of documents) {
    const parser = xmlParser();
    let depth = 0;
    let start = 0;
    let end = 0;
    let sectionStart = 0;
    parser.on('opentag', (tag) => {
      depth++;
      if (depth === 2 && tag.local === 'body') {
        start = parser.position;
        if (!prefix) prefix = xml.slice(0, start);
      }
      if (depth === 3 && tag.local === 'sectPr') sectionStart = xml.lastIndexOf('<', parser.position - 1);
    });
    parser.on('closetag', (tag) => {
      if (depth === 2 && tag.local === 'body') {
        end = xml.lastIndexOf('<', parser.position - 1);
        suffix = xml.slice(end);
      }
      depth--;
    });
    parser.write(xml).close();
    bodies.push(xml.slice(start, sectionStart || end));
    section = sectionStart ? xml.slice(sectionStart, end) : '';
  }
  return prefix + bodies.join('') + section + suffix;
}
