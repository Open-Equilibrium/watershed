'use strict';
const DOCUMENT_XML_LENGTH = 8 * 1024 * 1024;
const DOCUMENT_NODES = 100000;
const DOCUMENT_DEPTH = 100;
const OPEN_DOCUMENT = 'urn:oasis:names:tc:opendocument:xmlns:';
const DOCUMENT_PREFIXES = {
  [`${OPEN_DOCUMENT}office:1.0`]: 'office',
  [`${OPEN_DOCUMENT}style:1.0`]: 'style',
  [`${OPEN_DOCUMENT}table:1.0`]: 'table',
  [`${OPEN_DOCUMENT}text:1.0`]: 'text',
  [`${OPEN_DOCUMENT}drawing:1.0`]: 'draw',
  [`${OPEN_DOCUMENT}xsl-fo-compatible:1.0`]: 'fo',
  [`${OPEN_DOCUMENT}svg-compatible:1.0`]: 'svg',
  [`${OPEN_DOCUMENT}presentation:1.0`]: 'presentation',
  [`${OPEN_DOCUMENT}manifest:1.0`]: 'manifest',
  'http://openoffice.org/2010/draw': 'drawooo',
  'urn:org:documentfoundation:names:experimental:office:xmlns:loext:1.0': 'loext',
  'http://www.w3.org/1999/xlink': 'xlink',
  'http://www.w3.org/XML/1998/namespace': 'xml',
};

function documentXml(bytes) {
  const source = xmlDecoder(bytes).decode(bytes);
  if (source.length > DOCUMENT_XML_LENGTH) badXml();
  const named = ({ uri, local, name }) =>
    uri === '' ? local : uri in DOCUMENT_PREFIXES ? `${DOCUMENT_PREFIXES[uri]}:${local}` : `{${uri}}${local}`;
  const root = { name: 'root', attrs: {}, children: [], text: '' };
  const path = [root];
  let nodes = 0;
  const add = (node) => {
    if (++nodes > DOCUMENT_NODES) refuse('xml-too-much-content');
    path.at(-1).children.push(node);
    return node;
  };
  const written = (text) => add({ name: '#text', attrs: {}, children: [], text });
  const parser = xmlParser('xml-invalid');
  parser.on('opentag', (tag) => {
    if (path.length > DOCUMENT_DEPTH) refuse('xml-too-deep');
    const attrs = Object.fromEntries(Object.values(tag.attributes).map((attribute) => [named(attribute), attribute.value]));
    path.push(add({ name: named(tag), attrs, children: [], text: '' }));
  });
  parser.on('closetag', () => path.pop());
  parser.on('text', written);
  parser.on('cdata', written);
  parser.write(source.replace(/^(\ufeff?(?:\s|<\?[\s\S]*?\?>|<!--[\s\S]*?-->)*)<!DOCTYPE\s[^<>[\]]*(?:\[\s*\]\s*)?>/i, '$1')).close();
  return root;
}

function find(node, name, skip) {
  const matches = [];
  const visit = (parent) => {
    for (const child of parent.children) {
      if (child.name === skip) continue;
      if (child.name === name) matches.push(child);
      else visit(child);
    }
  };
  visit(node);
  return matches;
}

function repeated(value, most, least = 1) {
  const count = value === undefined ? 1 : value.trim() ? Number(value) : Number.NaN;
  if (!Number.isSafeInteger(count) || count < least) refuse('repeated-content-invalid');
  return Math.min(count, most);
}

function plainText(node) {
  switch (node.name) {
    case '#text':
      return node.text;
    case 'office:annotation':
      return '';
    case 'text:s':
      return ' '.repeat(repeated(node.attrs['text:c'], 100, 0));
    case 'text:tab':
      return '\t';
    case 'text:line-break':
      return '\n';
  }
  const text = node.children.map(plainText).join('');
  return node.name === 'text:ruby-text' ? (text.trim() ? `(${text})` : '') : text;
}

const escapeHtml = (value) =>
  value.replaceAll('&', '&amp;').replaceAll('<', '&lt;').replaceAll('>', '&gt;').replaceAll('"', '&quot;');

function insideDocument(href) {
  if (/^(?:[a-z][a-z\d+.-]*:|\/|\\)/i.test(href)) return null;
  const parts = [];
  try {
    for (const part of decodeURIComponent(href.split(/[?#]/, 1)[0]).split('/')) {
      if (part === '..' && parts.pop() === undefined) return null;
      if (part !== '..' && part !== '' && part !== '.') parts.push(part);
    }
  } catch {
    return null;
  }
  return parts.join('/');
}
