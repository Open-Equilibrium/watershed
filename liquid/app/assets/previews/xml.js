'use strict';
const XML_NAME = /[^\s/>=<"'&!?]+/y;
const XML_ATTRIBUTE = /\s+([^\s/>=<"'&!?]+)\s*=\s*(?:"([^"<]*)"|'([^'<]*)')/y;
const XML_TAG_END = /\s*(\/?)>/y;
const XML_REFERENCE = /&(?:#(\d{1,7})|#x([\da-f]{1,6})|(amp|lt|gt|quot|apos));|&/gi;
const XML_CONTROL = /[\u0000-\u0008\u000b\u000c\u000e-\u001f\ufffe\uffff]/;
const XML_NAMED = { amp: '&', lt: '<', gt: '>', quot: '"', apos: "'" };
const XML_SCOPE = { xml: 'http://www.w3.org/XML/1998/namespace', xmlns: 'http://www.w3.org/2000/xmlns/', '': '' };

const badXml = () => refuse('xml-invalid');

function xmlText(text) {
  if (XML_CONTROL.test(text)) badXml();
  const plain = text.includes('\r') ? text.replace(/\r\n?/g, '\n') : text;
  if (!plain.includes('&')) return plain;
  return plain.replace(XML_REFERENCE, (_, decimal, hex, name) => {
    if (name) return XML_NAMED[name] ?? badXml();
    const point = decimal ? Number(decimal) : hex ? parseInt(hex, 16) : 0;
    if (point === 0 || point > 0x10ffff || (point >= 0xd800 && point < 0xe000)) badXml();
    return String.fromCodePoint(point);
  });
}

function xmlParser(declared = 'office-xml-declarations') {
  const listeners = {};
  const open = [];
  const scopes = [XML_SCOPE];
  let unfinished = false;
  let rooted = false;
  const say = (event, value) => listeners[event]?.(value);
  const expanded = (name, attribute) => {
    const colon = name.indexOf(':');
    const prefix = colon < 0 ? '' : name.slice(0, colon);
    const local = name.slice(colon + 1);
    if (local === '' || colon === 0 || local.includes(':')) badXml();
    const uri = colon < 0 && attribute ? '' : scopes.at(-1)[prefix];
    if (uri === undefined) badXml();
    return { name, prefix, local, uri };
  };
  const opened = (source, start) => {
    XML_NAME.lastIndex = start + 1;
    const name = XML_NAME.exec(source)?.[0];
    if (!name) badXml();
    let at = XML_NAME.lastIndex;
    const given = [];
    const declares = {};
    let declaring = false;
    for (;;) {
      XML_ATTRIBUTE.lastIndex = at;
      const found = XML_ATTRIBUTE.exec(source);
      if (!found) break;
      at = XML_ATTRIBUTE.lastIndex;
      const value = xmlText((found[2] ?? found[3]).replace(/[\t\n\r]/g, ' '));
      given.push([found[1], value]);
      if (found[1] === 'xmlns' || found[1].startsWith('xmlns:')) {
        declares[found[1].slice(6)] = value;
        declaring = true;
      }
    }
    XML_TAG_END.lastIndex = at;
    const end = XML_TAG_END.exec(source);
    if (!end) badXml();
    if (declaring) scopes.push(Object.assign(Object.create(scopes.at(-1)), declares));
    const tag = Object.assign(expanded(name, false), { ns: declares, declaring, attributes: Object.create(null), isSelfClosing: end[1] === '/' });
    for (const [key, value] of given) {
      if (tag.attributes[key]) badXml();
      tag.attributes[key] = Object.assign(key === 'xmlns' ? { name: key, prefix: '', local: key, uri: XML_SCOPE.xmlns } : expanded(key, true), { value });
    }
    parser.position = XML_TAG_END.lastIndex;
    return tag;
  };
  const closed = (tag) => {
    say('closetag', tag);
    open.pop();
    if (tag.declaring) scopes.pop();
  };
  const parser = {
    start: 0,
    position: 0,
    on(event, listener) {
      listeners[event] = listener;
      return parser;
    },
    write(source) {
      const beyond = (mark, from) => {
        const at = source.indexOf(mark, from);
        if (at < 0) unfinished = true;
        return at;
      };
      let at = source.charCodeAt(0) === 0xfeff ? 1 : 0;
      while (at < source.length) {
        const start = source.indexOf('<', at);
        const end = start < 0 ? source.length : start;
        if (end > at) {
          const raw = source.slice(at, end);
          if (raw.includes(']]>')) badXml();
          if (open.length > 0) {
            parser.position = end;
            say('text', xmlText(raw));
          } else if (raw.trim() !== '') badXml();
        }
        if (start < 0) break;
        const next = source[start + 1];
        if (next === '!') {
          if (source.startsWith('<!--', start)) {
            const stop = beyond('-->', start + 4);
            if (stop < 0) return parser;
            at = stop + 3;
          } else if (source.startsWith('<![CDATA[', start)) {
            const stop = beyond(']]>', start + 9);
            if (stop < 0) return parser;
            if (open.length === 0) badXml();
            at = parser.position = stop + 3;
            say('cdata', source.slice(start + 9, stop).replace(/\r\n?/g, '\n'));
          } else refuse(declared);
          continue;
        }
        const stop = beyond(next === '?' ? '?>' : '>', start + 1);
        if (stop < 0) return parser;
        if (next === '?') {
          at = stop + 2;
          continue;
        }
        if (next === '/') {
          const tag = open.at(-1);
          if (!tag || source.slice(start + 2, stop).trimEnd() !== tag.name) badXml();
          parser.start = start;
          at = parser.position = stop + 1;
          closed(tag);
          continue;
        }
        if (open.length === 0 && rooted) badXml();
        rooted = true;
        const tag = opened(source, start);
        at = parser.position;
        parser.start = start;
        open.push(tag);
        say('opentag', tag);
        if (tag.isSelfClosing) closed(tag);
      }
      return parser;
    },
    close() {
      if (unfinished || !rooted || open.length > 0) badXml();
    },
  };
  return parser;
}

const escapeHtml = (value) =>
  value.replaceAll('&', '&amp;').replaceAll('<', '&lt;').replaceAll('>', '&gt;').replaceAll('"', '&quot;');

const attributeOf = (tag, local) => Object.values(tag.attributes).find((attribute) => attribute.local === local)?.value;

function withoutTags(xml, unwanted) {
  const parser = xmlParser();
  let kept = '';
  let offset = 0;
  let depth = 0;
  let within = 0;
  parser.on('opentag', (tag) => {
    depth++;
    if (!unwanted(tag, depth) || within) return;
    within = depth;
    kept += xml.slice(offset, parser.start);
  });
  parser.on('closetag', () => {
    if (depth-- !== within) return;
    within = 0;
    offset = parser.position;
  });
  parser.write(xml).close();
  return kept + xml.slice(offset);
}

function xmlDecoder(bytes) {
  if ((bytes[0] === 0xff && bytes[1] === 0xfe) || (bytes[0] === 0x3c && bytes[1] === 0)) return new TextDecoder('utf-16le');
  if ((bytes[0] === 0xfe && bytes[1] === 0xff) || (bytes[0] === 0 && bytes[1] === 0x3c)) return new TextDecoder('utf-16be');
  const declaration = new TextDecoder().decode(bytes.subarray(0, 256));
  const label = /^<\?xml\s[^?]*\bencoding\s*=\s*["']([^"']+)["']/i.exec(declaration)?.[1];
  try {
    return new TextDecoder(label);
  } catch {
    return badXml();
  }
}
