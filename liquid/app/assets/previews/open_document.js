'use strict';
const TABLE_ROWS = 500;
const TABLE_COLUMNS = 50;
const RENDERED_BYTES = 16 * 1024 * 1024;
const PICTURE_BYTES = 4 * 1024 * 1024;
const PICTURE_TYPES = { png: 'png', jpg: 'jpeg', jpeg: 'jpeg', gif: 'gif', webp: 'webp' };
const NUMBER_FORMAT = 'style:num-format';
const UNDERLINE = 'style:text-underline-style';
const STRIKE = 'style:text-line-through-style';
const ODF_UNSHOWN = new Set(
  ('office:annotation presentation:notes svg:title svg:desc text:tracked-changes office:scripts draw:object ' +
    'draw:object-ole text:table-of-content-source text:illustration-index-source text:table-index-source ' +
    'text:object-index-source text:user-index-source text:alphabetical-index-source text:bibliography-source ' +
    'table:covered-table-cell').split(' '),
);
const ODF_TAGS = {
  'text:p': 'p',
  'text:h': 'h2',
  'text:span': 'span',
  'text:list-item': 'li',
  'table:table': 'table',
  'table:table-row': 'tr',
  'table:table-cell': 'td',
  'text:ruby': 'ruby',
  'text:ruby-text': 'rt',
};
const NO_MARKS = { marks: [], off: [], script: undefined, normalWeight: false, normalStyle: false };

const isParagraph = ({ name }) => name === 'text:p' || name === 'text:h';
const isDrawing = ({ name }) => name.startsWith('draw:');
const withoutMarker = (item) =>
  item.name === 'text:list-item' && item.children.some(({ name }) => name === 'text:list') && !item.children.some(isParagraph);

function listStart(node) {
  const start = node?.attrs['text:start-value']?.trim();
  if (!/^[+-]?\d+$/.test(start ?? '')) return undefined;
  const value = Number(start);
  return value >= 0 && value <= 0x7fffffff ? value : undefined;
}

function styleLine(styles, family, name = '') {
  const line = [];
  let style = styles.get(`auto\n${family}\n${name}`) ?? styles.get(`common\n${family}\n${name}`);
  while (style && !line.includes(style)) {
    line.push(style);
    style = styles.get(`common\n${family}\n${style.attrs['style:parent-style-name'] ?? ''}`);
  }
  return line;
}

function styleHides(styles, family, name) {
  for (const style of styleLine(styles, family, name)) {
    const display = find(style, 'style:text-properties')[0]?.attrs['text:display']?.trim();
    if (display) return display === 'none';
  }
  return undefined;
}

function styleMarks(styles, family, name) {
  const found = {};
  for (const style of styleLine(styles, family, name)) {
    const properties = find(style, 'style:text-properties', 'text:list-style')[0]?.attrs ?? {};
    for (const key of ['fo:font-weight', 'fo:font-style', UNDERLINE, STRIKE, 'style:text-position'])
      found[key] ??= properties[key]?.trim();
  }
  const { 'fo:font-weight': weight = '', 'fo:font-style': slant, 'style:text-position': position } = found;
  const raised = /^su(?:per|b)/.test(position ?? '') ? (position.startsWith('super') ? 1 : -1) : Math.sign(parseFloat(position ?? '') || 0);
  const on = (value) => Boolean(value) && value !== 'none' && value !== 'normal';
  return {
    marks: [
      ...(/^(?:bold|[6-9]00)$/.test(weight) ? ['strong'] : []),
      ...(on(slant) ? ['em'] : []),
      ...(on(found[UNDERLINE]) ? ['u'] : []),
      ...(on(found[STRIKE]) ? ['s'] : []),
    ],
    off: [...(found[UNDERLINE] === 'none' ? ['u'] : []), ...(found[STRIKE] === 'none' ? ['s'] : [])],
    script: position === undefined ? undefined : raised > 0 ? 'sup' : raised < 0 ? 'sub' : null,
    normalWeight: /^(?:normal|400)$/.test(weight),
    normalStyle: slant === 'normal',
  };
}

function fieldHides(field) {
  const condition = (field.attrs['text:condition'] ?? '').trim().replace(/^ooow:/, '').trim();
  if (condition === '' || /^false$/i.test(condition)) return false;
  if (/^true$/i.test(condition)) return true;
  return /^[+-]?(?:\d+\.?\d*|\.\d+)$/.test(condition) ? Number(condition) !== 0 : undefined;
}

const TOP_LEVEL = {
  alt: '', inRepeatedRow: false, listStyle: '', listLevel: 0, numbering: undefined, ends: null, hidden: false, script: null, lines: [],
};

function documentWriter(parts, styles, hiddenLayers) {
  let written = 0;
  let notes = [];
  let slide = 0;
  let pageName = '';
  const reserve = (length) => {
    written += length;
    if (written > RENDERED_BYTES) refuse('rendered-too-large');
  };
  const counted = (html) => {
    reserve(html.length);
    return html;
  };
  const lined = (lines, html) => lines.reduceRight((inner, mark) => `<${mark}>${inner}</${mark}>`, html);

  const picture = (href, alt) => {
    const path = insideDocument(href ?? '');
    const type = PICTURE_TYPES[path?.split('.').at(-1).toLowerCase()];
    const bytes = type && parts.get(path);
    if (!bytes || bytes.length > PICTURE_BYTES || !imageSize(bytes)) return '';
    reserve(4 * Math.ceil(bytes.length / 3) + 100);
    return `<img src="data:image/${type};base64,${toBase64(bytes)}" alt="${counted(escapeHtml(alt))}">`;
  };

  const slideField = (node) => {
    if (slide === 0) return undefined;
    if (node.name === 'text:page-number' && plainText(node) === '<number>') return String(slide);
    if (!['loext:page-name', 'text:page-name'].includes(node.name) || plainText(node) !== '<slide-name>') return undefined;
    return pageName && pageName !== `page${slide}` ? pageName : `Slide ${slide}`;
  };

  const note = (node, lines) => {
    const mark = `<sup>${escapeHtml(find(node, 'text:note-citation', 'text:note-body').map(plainText).join(''))}</sup>`;
    const body = find(node, 'text:note-body')[0];
    const html = body ? write(body, { ...TOP_LEVEL, ends: new Map() }).trimStart() : '';
    const open = /^<p(?:\s[^>]*)?>/.exec(html)?.[0];
    notes.push(open ? `${open}${counted(mark)}${html.slice(open.length)}` : `${counted(`<p>${mark}</p>`)}${html}`);
    return counted(lined(lines, mark));
  };

  const fieldsHide = (node) => {
    const own = (parent) =>
      parent.children.flatMap((child) => (child.name === 'text:hidden-paragraph' ? [child] : isParagraph(child) ? [] : own(child)));
    const fields = own(node);
    return fields.length > 0 && fields.every(fieldHides);
  };

  const unshown = ({ name, attrs }) =>
    ODF_UNSHOWN.has(name) ||
    (name === 'text:section' && attrs['text:display']?.trim() === 'none') ||
    ['none', 'printer'].includes(attrs['drawooo:display']?.trim()) ||
    hiddenLayers.has(attrs['draw:layer']);

  const marksOf = (node) => {
    if (isParagraph(node)) return styleMarks(styles, 'paragraph', node.attrs['text:style-name']);
    if (node.name === 'text:span') return styleMarks(styles, 'text', node.attrs['text:style-name']);
    if (!isDrawing(node)) return undefined;
    if (node.attrs['draw:style-name']) return styleMarks(styles, 'graphic', node.attrs['draw:style-name']);
    if (node.attrs['presentation:style-name']) return styleMarks(styles, 'presentation', node.attrs['presentation:style-name']);
    return undefined;
  };

  const forgetSlideLists = (ends) => ends.forEach((_, key) => key.startsWith('\nslide') && ends.delete(key));

  const numbered = (node, place, levelStyle, numbering, key) => {
    const { ends } = place;
    const topOfSlide = slide > 0 && node.name === 'text:list' && place.listLevel === 1;
    const shape = [NUMBER_FORMAT, 'style:num-prefix', 'style:num-suffix'].map((name) => levelStyle?.attrs[name]);
    const slideKey = `\nslide${[...shape, listStart(levelStyle) ?? 1].join('\n')}`;
    const continues = node.attrs['text:continue-numbering'];
    const from =
      node.attrs['text:continue-list'] ??
      (continues === 'true' ? key : topOfSlide && continues === undefined ? slideKey : undefined);
    const before = from === undefined ? undefined : ends.get(from);
    let start = before === undefined ? listStart(numbering) : before + 1;
    let seen = before !== undefined;
    let last = (start ?? 1) - 1;
    for (const item of node.children) {
      if (item.name !== 'text:list-item') continue;
      if (!withoutMarker(item)) last = listStart(item) ?? last + 1;
      else if (!seen) start = ++last + 1;
      seen = true;
    }
    ends.set(key, last);
    if (topOfSlide) {
      forgetSlideLists(ends);
      ends.set(slideKey, last);
    }
    if (node.attrs['xml:id']) ends.set(node.attrs['xml:id'], last);
    return start;
  };

  function write(node, place) {
    const { hidden, script, lines, ends } = place;
    const field = slideField(node);
    if (node.name === '#text' || field !== undefined) {
      const text = hidden ? '' : lined(lines, escapeHtml(field ?? plainText(node)));
      if (hidden || (field ?? plainText(node)) === '') return '';
      return counted(script ? `<${script}>${text}</${script}>` : text);
    }
    if (hidden && ['text:s', 'text:tab', 'text:line-break', 'text:note', 'draw:image'].includes(node.name)) return '';
    switch (node.name) {
      case 'text:s':
      case 'text:tab': {
        const space = node.name === 'text:tab' ? '&#9;' : plainText(node);
        return space && counted(lined(lines, `<span data-odf-whitespace>${space}</span>`));
      }
      case 'text:line-break':
        return counted('<br>');
      case 'text:note':
        return note(node, lines);
      case 'draw:image':
        return picture(node.attrs['xlink:href'], place.alt);
      case 'text:hidden-text': {
        const value = node.attrs['text:string-value'];
        const hides = fieldHides(node);
        if (hides) return '';
        if (hides === false && value !== undefined) return hidden ? '' : counted(lined(lines, escapeHtml(value)));
      }
    }
    const paragraph = isParagraph(node);
    if ((paragraph && fieldsHide(node)) || unshown(node)) return '';

    const list = node.name === 'text:list';
    const inList = node.name === 'text:list-item' || node.name === 'text:list-header';
    const listStyle = list ? node.attrs['text:style-name'] || place.listStyle : inList ? place.listStyle : '';
    const listLevel = list ? place.listLevel + 1 : inList ? place.listLevel : 0;
    const levelStyle = list
      ? styles.get(listStyle)?.children.find(
          ({ name, attrs }) =>
            name === 'text:list-level-style-number' && attrs['text:level'] === String(listLevel) && attrs[NUMBER_FORMAT] !== undefined,
        )
      : undefined;
    const numbering = levelStyle?.attrs[NUMBER_FORMAT] ? levelStyle : undefined;
    const own = marksOf(node);
    const boxed = isDrawing(node) && node.name !== 'draw:text-box';
    const inherited = boxed ? [] : lines;
    const inline = paragraph || node.name === 'text:span';
    const childHidden = inline ? (styleHides(styles, paragraph ? 'paragraph' : 'text', node.attrs['text:style-name']) ?? hidden) : hidden;
    if (slide > 0 && (isDrawing(node) || node.name === 'table:table-cell')) forgetSlideLists(ends);
    const within = {
      alt:
        node.name === 'draw:frame'
          ? ['svg:title', 'svg:desc']
              .map((name) => node.children.find((child) => child.name === name))
              .map((child) => (child ? plainText(child).trim() : ''))
              .filter(Boolean)
              .join(' ')
          : '',
      inRepeatedRow: node.name === 'table:table-row' ? Number(node.attrs['table:number-rows-repeated']) > 1 : place.inRepeatedRow,
      listStyle,
      listLevel,
      numbering,
      ends,
      hidden: childHidden,
      script: own?.script !== undefined ? own.script : boxed ? null : script,
      lines: own ? ['u', 's'].filter((mark) => !own.off.includes(mark) && (own.marks.includes(mark) || inherited.includes(mark))) : inherited,
    };

    let inner = '';
    const runs = [];
    for (const child of inline ? node.children.flatMap((item) => (item.name === 'text:a' ? item.children : [item])) : node.children) {
      const html = write(child, within);
      inner += html;
      const framed =
        inline && (isDrawing(child) || (child.name === 'text:span' && child.children.length > 0 && child.children.every(isDrawing)));
      const last = runs.at(-1);
      if (last?.framed === framed) last.html += html;
      else if (html) runs.push({ html, framed });
    }
    if ((paragraph && childHidden && !inner) || withoutMarker(node)) return inner;
    const level = node.name === 'text:h' ? Number(node.attrs['text:outline-level']) : NaN;
    const tag = list ? (numbering ? 'ol' : 'ul') : level >= 1 && Number.isSafeInteger(level) ? `h${Math.min(level, 6)}` : ODF_TAGS[node.name];
    if (tag === 'span' && (childHidden || !inner)) return inner;

    const { marks, normalWeight, normalStyle } = own ?? NO_MARKS;
    const kept = marks.filter((mark) => mark === 'em' || (mark === 'strong' && node.name !== 'text:h'));
    const content = runs.length > 0 ? runs.map(({ html, framed }) => (framed ? html : lined(kept, html))).join('') : lined(kept, inner);
    if (!tag) {
      reserve(content.length - inner.length);
      return content;
    }
    const count =
      tag === 'tr' ? repeated(node.attrs['table:number-rows-repeated'], TABLE_ROWS)
      : tag === 'td' ? repeated(node.attrs['table:number-columns-repeated'], TABLE_COLUMNS)
      : 1;
    const start = numbering ? numbered(node, { ends, listLevel }, levelStyle, numbering, `${listStyle}\n${listLevel}`)
      : tag === 'li' && place.numbering ? listStart(node)
      : undefined;
    if (slide > 0 && list && listLevel === 1 && !numbering) forgetSlideLists(ends);
    let attributes = start === undefined ? '' : ` ${tag === 'ol' ? 'start' : 'value'}="${start}"`;
    if (normalWeight) attributes += ' data-odf-normal-weight';
    if (normalStyle) attributes += ' data-odf-normal-style';
    if (levelStyle?.attrs[NUMBER_FORMAT] === '') attributes += ' data-odf-unmarked';
    if (/^[aAiI]$/.test(numbering?.attrs[NUMBER_FORMAT] ?? '')) attributes += ` type="${numbering.attrs[NUMBER_FORMAT]}"`;
    if (tag === 'li' && place.numbering) {
      const { 'style:num-prefix': prefix = '', 'style:num-suffix': suffix, [NUMBER_FORMAT]: format = '' } = place.numbering.attrs;
      if (prefix || (suffix ?? '.') !== '.')
        attributes += ` data-odf-prefix="${escapeHtml(prefix)}" data-odf-suffix="${escapeHtml(suffix ?? '')}" data-odf-format="${escapeHtml(format)}"`;
    }
    if (tag === 'td' && count === 1) {
      const spans = [
        ['colspan', 'table:number-columns-spanned', TABLE_COLUMNS],
        ['rowspan', 'table:number-rows-spanned', place.inRepeatedRow ? 1 : TABLE_ROWS],
      ];
      for (const [name, key, most] of spans) {
        const span = Number(node.attrs[key]);
        if (most > 1 && Number.isSafeInteger(span) && span > 1) attributes += ` ${name}="${Math.min(span, most)}"`;
      }
    }
    const blank = paragraph && !inner && !plainText(node);
    const html = `<${tag}${attributes}>${blank ? '<br>' : content}</${tag}>`;
    reserve(count * html.length - inner.length);
    return html.repeat(count);
  }

  return (page, number) => {
    slide = number;
    pageName = page.attrs['draw:name']?.trim() ?? '';
    notes = [];
    const html = write(page, { ...TOP_LEVEL, ends: new Map() });
    return {
      title: pageName ? page.attrs['draw:name'] : null,
      html: notes.length > 0 ? `${html}${counted('<hr>')}${notes.join('')}` : html,
    };
  };
}

function withoutDrawings(node) {
  return { ...node, children: node.children.filter((child) => !isDrawing(child)).map(withoutDrawings) };
}

function raisedDigits(node, styles, script = null) {
  if (node.name === '#text') {
    if (!script || !/^(?:[+−-]?\d+[+−-]?|[+−-])$/u.test(node.text)) return node;
    const glyphs = script === 'sup' ? '⁰¹²³⁴⁵⁶⁷⁸⁹⁺⁻' : '₀₁₂₃₄₅₆₇₈₉₊₋';
    return { ...node, text: node.text.replace(/[\d+−-]/gu, (sign) => glyphs[sign === '+' ? 10 : /\d/.test(sign) ? Number(sign) : 11]) };
  }
  const own = node.name === 'text:span' ? styleMarks(styles, 'text', node.attrs['text:style-name']).script : undefined;
  return { ...node, children: node.children.map((child) => raisedDigits(child, styles, own === undefined ? script : own)) };
}

function cellText(cell, styles) {
  if (cell.name === 'table:covered-table-cell') return '';
  const shown = cell.children.filter((child) => child.name !== 'office:annotation' && !isDrawing(child));
  const paragraphs = shown
    .map((child) => raisedDigits(withoutDrawings(child), styles))
    .flatMap((child) => (child.name === 'text:p' ? [child] : find(child, 'text:p')))
    .map(plainText);
  if (paragraphs.some(Boolean)) return paragraphs.join('\n');
  if (cell.children.some((child) => child.name === 'text:p' && child.children.length === 0)) return '';
  const kinds = ['value', 'date-value', 'time-value', 'boolean-value', 'string-value'];
  return kinds.map((kind) => cell.attrs[`office:${kind}`]).find(Boolean) ?? '';
}

function sheetOf(table, styles, spend) {
  const shown = (node) => !['collapse', 'filter'].includes(node.attrs['table:visibility']?.trim());
  const beyond = (start, value) => {
    const end = start + repeated(value, Number.MAX_SAFE_INTEGER);
    return Number.isSafeInteger(end) ? end : refuse('repeated-content-invalid');
  };
  const columns = [];
  const omitted = [];
  const showColumns = (start, end) => {
    let at = start;
    while (at < end && columns.length < TABLE_COLUMNS) columns.push(at++);
    if (at < end) omitted.push({ start: at, end });
  };
  let column = 0;
  for (const node of find(table, 'table:table-column')) {
    const end = beyond(column, node.attrs['table:number-columns-repeated']);
    if (shown(node)) showColumns(column, end);
    column = end;
  }
  showColumns(column, Number.MAX_SAFE_INTEGER);

  const rows = [];
  const numbers = [];
  let empty = [];
  let truncated = false;
  let next = 0;
  for (const row of find(table, 'table:table-row')) {
    const first = next;
    next = beyond(first, row.attrs['table:number-rows-repeated']);
    if (!shown(row)) continue;
    const cells = [];
    let at = 0;
    for (const cell of row.children) {
      if (cell.name !== 'table:table-cell' && cell.name !== 'table:covered-table-cell') continue;
      const value = cellText(cell, styles);
      const end = beyond(at, cell.attrs['table:number-columns-repeated']);
      const covers = () => (columns[cells.length] ?? Infinity) < end;
      if (covers() && value.length > 10000) refuse('ods-cell-too-large');
      while (covers()) cells.push(value);
      const from = at;
      truncated ||= value !== '' && omitted.some((gap) => gap.end > from && gap.start < end);
      at = end;
    }
    while (cells.at(-1) === '') cells.pop();
    const count = Math.min(next - first, TABLE_ROWS + 1);
    if (cells.length === 0) {
      for (let index = 0; index < count && empty.length <= TABLE_ROWS; index++) empty.push(first + index);
      continue;
    }
    for (const index of empty.slice(0, TABLE_ROWS - rows.length)) {
      rows.push([]);
      numbers.push(index);
    }
    empty = [];
    truncated ||= rows.length + count > TABLE_ROWS;
    if (rows.length >= TABLE_ROWS) break;
    const length = cells.reduce((sum, cell) => sum + cell.length, 0);
    for (let index = 0; index < count && rows.length < TABLE_ROWS; index++) {
      spend(length);
      rows.push(cells);
      numbers.push(first + index);
    }
  }
  const name = table.attrs['table:name'];
  const width = rows.reduce((most, row) => Math.max(most, row.length), 0);
  return { name: name?.trim() ? name : null, rows, numbers, columns: columns.slice(0, width), truncated };
}

function openSheets(root) {
  const tables = find(root, 'table:table');
  const styles = new Map();
  const hidden = new Set();
  for (const style of find(root, 'style:style', 'office:body')) {
    const { 'style:name': name, 'style:family': family } = style.attrs;
    if (family === 'text') styles.set(`auto\ntext\n${name}`, style);
    if (family === 'table' && find(style, 'style:table-properties')[0]?.attrs['table:display']?.trim() === 'false') hidden.add(name);
  }
  const visible = tables.filter((table) => !hidden.has(table.attrs['table:style-name']));
  if (visible.length === 0 || tables.length > 100) refuse('ods-sheet-count');
  let length = 0;
  const spend = (more) => {
    length += more;
    if (length > DOCUMENT_XML_LENGTH) refuse('ods-too-much-text');
  };
  return { type: 'sheets', sheets: visible.map((table) => sheetOf(table, styles, spend)) };
}

function openPages(root, parts, kind) {
  const pages = find(root, kind === 'odp' ? 'draw:page' : 'office:text');
  if (pages.length === 0 || pages.length > 500) refuse('odf-page-count');
  const styles = new Map();
  const hiddenLayers = new Set();
  let common = [];
  try {
    const source = parts.get('styles.xml');
    const shared = source?.length ? documentXml(source) : null;
    if (shared) {
      common = find(shared, 'office:styles');
      if (kind === 'odp')
        for (const { attrs } of find(shared, 'draw:layer'))
          if (attrs['draw:name'] && ['none', 'printer'].includes(attrs['draw:display']?.trim())) hiddenLayers.add(attrs['draw:name']);
    }
  } catch (cause) {
    if (!cause.code) throw cause;
  }
  for (const [origin, part] of [...common.map((part) => ['common', part]), ['auto', root]]) {
    for (const style of find(part, 'text:list-style', 'office:body')) if (style.attrs['style:name']) styles.set(style.attrs['style:name'], style);
    for (const style of find(part, 'style:style', 'office:body')) {
      const { 'style:name': name, 'style:family': family } = style.attrs;
      if (name && ['text', 'paragraph', 'graphic', 'presentation'].includes(family)) styles.set(`${origin}\n${family}\n${name}`, style);
    }
  }
  const write = documentWriter(parts, styles, hiddenLayers);
  return {
    type: 'document',
    navigation: kind === 'odp' ? 'slide' : 'page',
    pages: pages.map((page, index) => write(page, kind === 'odp' ? index + 1 : 0)),
  };
}

function openDocument(bytes, kind, password) {
  const parts = readParts(bytes, password);
  unlockOpenDocument(parts, password);
  const content = parts.get('content.xml');
  if (!content?.length) refuse('odf-no-content');
  const root = documentXml(content);
  return kind === 'ods' ? openSheets(root) : openPages(root, parts, kind);
}
