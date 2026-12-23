'use strict';
const OFFICE_ENTRIES = 2048;
const OFFICE_BYTES = 50 * 1024 * 1024;
const OFFICE_PART_BYTES = 8 * 1024 * 1024;
const WORKBOOK_BYTES = 128 * 1024 * 1024;
const WORKBOOK_PART_BYTES = 64 * 1024 * 1024;
const WORKBOOK_RATIO = 200;
const OFFICE_ROOTS = { docx: 'word/document.xml', xlsx: 'xl/workbook.xml', pptx: 'ppt/presentation.xml' };

const officeXml = (bytes) =>
  xmlDecoder(bytes)
    .decode(bytes)
    .replace(/^(<\?xml\s[^?]*\bencoding\s*=\s*)["'][^"']+["']/i, '$1"UTF-8"');

const partText = (parts, path) => {
  const part = parts.get(path);
  return part === undefined ? '' : typeof part === 'string' ? part : officeXml(part);
};

const encodedSize = (bytes) => Math.ceil((bytes.length * 4) / 3);

function boundedEntries(bytes, password, { total, single, tooLarge = () => 'office-too-large-expanded' }) {
  let expanded = 0;
  return readZip(bytes, OFFICE_ENTRIES, 'office-too-many-entries')
    .filter((entry) => !entry.directory)
    .map(({ path, size, read }) => {
      expanded += size;
      if (expanded > total) refuse('office-too-large-expanded');
      return {
        path,
        content: () => {
          if (size > single(path)) refuse(tooLarge(path));
          return read(password, size, size);
        },
      };
    });
}

const utf8Part = (path, content) => (/\.(?:xml|rels)$/i.test(path) ? officeXml(content) : content);

function readWorkbook(bytes, password) {
  const total = Math.min(WORKBOOK_BYTES, Math.max(bytes.length * WORKBOOK_RATIO, OFFICE_PART_BYTES));
  const parts = new Map();
  for (const { path, content } of boundedEntries(bytes, password, { total, single: () => WORKBOOK_PART_BYTES }))
    parts.set(path, utf8Part(path, content()));
  return parts;
}

function readParts(bytes, password, prepared = (_, content) => content) {
  const parts = new Map();
  const single = (path) => (/\.xml$/i.test(path) ? OFFICE_PART_BYTES : OFFICE_BYTES);
  for (const { path, content } of boundedEntries(bytes, password, { total: OFFICE_BYTES, single })) parts.set(path, prepared(path, content()));
  return parts;
}

function readWord(bytes, password) {
  const root = OFFICE_ROOTS.docx;
  const types = wordPartTypes();
  const isMetadata = (path) => path === '[Content_Types].xml' || path.endsWith('.rels');
  const isMedia = (path) => path !== root && types.binary(path);
  const entries = boundedEntries(bytes, password, {
    total: OFFICE_BYTES,
    single: (path) => (path === root ? OFFICE_BYTES : OFFICE_PART_BYTES),
    tooLarge: (path) => (isMedia(path) ? 'office-too-large-expanded' : 'word-limited-auxiliary-markup'),
  }).sort((left, right) => Number(isMetadata(right.path)) - Number(isMetadata(left.path)));
  if (entries.some(({ path }) => path.includes('\\'))) refuse('word-limited-archive-paths');
  if (!entries.some(({ path }) => path === root)) refuse('office-not-open-xml');
  const parts = new Map();
  const costs = new Map();
  const mediaSizes = new Map();
  let markup = 0;
  let truncated = false;
  let word = null;
  for (const { path, content } of entries) {
    const roles = types.roles.get(path);
    if (path === root) {
      const xml = officeXml(content());
      const incomplete = xml.length > WORD_LIMITS.bodyBytes;
      truncated ||= incomplete;
      word = wordDocuments(xml.slice(0, WORD_LIMITS.bodyBytes), incomplete, wordSections(xml));
      continue;
    }
    if (isMedia(path)) {
      if (roles?.has('font')) continue;
      const media = content();
      mediaSizes.set(path, encodedSize(media));
      parts.set(path, media);
      continue;
    }
    const raw = content();
    for (const byte of raw) if (byte === 0x3c) markup++;
    if (markup > WORD_LIMITS.auxiliaryMarkup) refuse('word-limited-auxiliary-markup');
    let xml = officeXml(raw);
    if (isMetadata(path)) xml = types.metadata(path, xml);
    let cost = wordXmlCost(xml, roles);
    if (roles && [...roles].every((role) => WORD_DISABLED_PARTS.has(role))) continue;
    if (roles?.has('numbering') && cost.pictures.length > 0) {
      xml = omitXmlRanges(xml, cost.pictures);
      cost = wordXmlCost(xml, roles);
      truncated = true;
    }
    if (
      (roles?.has('styles') && (cost.bytes > WORD_LIMITS.styleBytes || cost.markup > WORD_LIMITS.styleUnits)) ||
      (roles?.has('numbering') && (cost.bytes > WORD_LIMITS.numberingBytes || cost.markup > WORD_LIMITS.numberingMarkup))
    ) {
      truncated = true;
      continue;
    }
    costs.set(path, cost);
    if (roles?.size === 1 && roles.has('image') && types.svg(path)) mediaSizes.set(path, encodedSize(raw));
    parts.set(path, xml);
  }
  return { parts, truncated: boundWord(parts, word, types, mediaSizes, costs) || truncated };
}

function boundWord(parts, word, types, mediaSizes, costs) {
  const expansion = wordExpansion(parts, types, mediaSizes, costs, word.documents);
  for (const path of expansion.omitted) costs.delete(path);
  let media = 0;
  let bytes = 0;
  let markup = 0;
  for (const cost of costs.values()) {
    bytes += cost.bytes;
    markup += cost.markup;
  }
  const used = new Set();
  const documents = [];
  for (const document of word.documents) {
    const own = wordXmlCost(document, undefined);
    const extra = expansion.costs.get(document);
    bytes += own.bytes + extra.bytes;
    markup += own.markup + extra.markup;
    media += extra.media;
    if (bytes > WORD_LIMITS.expandedBytes || markup > WORD_LIMITS.expandedMarkup || media > OFFICE_BYTES) break;
    for (const path of extra.images) used.add(path);
    documents.push(document);
  }
  if (documents.length === 0) refuse('word-limited-expanded-markup');
  for (const path of mediaSizes.keys()) if (!used.has(path)) parts.delete(path);
  parts.set(OFFICE_ROOTS.docx, withoutLostHeaders(parts, joinWordBatches(documents)));
  return word.truncated || expansion.truncated || documents.length < word.documents.length;
}

function withoutLostHeaders(parts, xml) {
  const references = new Map();
  const relations = partText(parts, 'word/_rels/document.xml.rels');
  if (relations) {
    const relationships = xmlParser();
    relationships.on('opentag', (tag) => {
      if (tag.local !== 'Relationship') return;
      const target = tag.attributes.Target?.value ?? '';
      if (isExternalWordTarget(tag.attributes.TargetMode?.value ?? '', target)) return;
      const type = tag.attributes.Type?.value ?? '';
      const path = resolveWordTarget('word/', target);
      if (path && parts.has(path)) references.set(tag.attributes.Id?.value ?? '', type.slice(type.lastIndexOf('/') + 1));
    });
    relationships.write(relations).close();
  }
  const lost = [];
  const parser = xmlParser();
  let start = -1;
  const isStory = (tag) => tag.local === 'headerReference' || tag.local === 'footerReference';
  parser.on('opentag', (tag) => {
    if (!isStory(tag)) return;
    const id = Object.values(tag.attributes).find((attribute) => attribute.local === 'id')?.value ?? '';
    if (references.get(id) !== tag.local.replace('Reference', '')) start = xml.lastIndexOf('<', parser.position - 1);
  });
  parser.on('closetag', (tag) => {
    if (start < 0 || !isStory(tag)) return;
    lost.push({ start, end: parser.position });
    start = -1;
  });
  parser.write(xml).close();
  return omitXmlRanges(xml, lost);
}

function storedZip(parts) {
  const encoder = new TextEncoder();
  const records = [];
  let at = 0;
  const record = (length, fields) => {
    const bytes = new Uint8Array(length);
    const view = viewOf(bytes);
    for (const [offset, size, value] of fields) size === 2 ? view.setUint16(offset, value, true) : view.setUint32(offset, value, true);
    return bytes;
  };
  const local = [];
  for (const [path, part] of parts) {
    const name = encoder.encode(path);
    const content = typeof part === 'string' ? encoder.encode(part) : part;
    const crc = crc32(content);
    const shared = (first) => [
      [first, 2, 20], [first + 2, 2, 0x800], [first + 10, 4, crc], [first + 14, 4, content.length],
      [first + 18, 4, content.length], [first + 22, 2, name.length],
    ];
    records.push(record(46, [[0, 4, 0x02014b50], [4, 2, 20], ...shared(6), [42, 4, at]]), name);
    local.push(record(30, [[0, 4, 0x04034b50], ...shared(4)]), name, content);
    at += 30 + name.length + content.length;
  }
  const size = records.reduce((length, part) => length + part.length, 0);
  const end = record(22, [[0, 4, 0x06054b50], [8, 2, parts.size], [10, 2, parts.size], [12, 4, size], [16, 4, at]]);
  return joined(...local, ...records, end);
}

function prepareOffice(bytes, kind, password) {
  const plain = isCompoundFile(bytes) ? decryptOffice(bytes, password) : bytes;
  let parts;
  let truncated = false;
  let view = null;
  if (kind === 'docx') ({ parts, truncated } = readWord(plain, password));
  else parts = kind === 'xlsx' ? readWorkbook(plain, password) : readParts(plain, password, utf8Part);
  if (!parts.has(OFFICE_ROOTS[kind])) refuse('office-not-open-xml');
  if (kind === 'xlsx') ({ truncated, view } = boundWorkbook(parts));
  return { bytes: storedZip(parts), truncated, view };
}
