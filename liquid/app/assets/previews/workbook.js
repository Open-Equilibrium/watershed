'use strict';
const WORKBOOK_ROWS = 250000;
const WORKBOOK_COLUMNS = 1024;
const digitAdvances = new Map([
  ['arial', 0.5562],
  ['helvetica', 0.5562],
  ['liberation sans', 0.5562],
  ['arimo', 0.5562],
  ['times new roman', 0.5],
  ['liberation serif', 0.5],
  ['tinos', 0.5],
  ['courier new', 0.6001],
  ['liberation mono', 0.6001],
  ['cousine', 0.6001],
  ['cambria', 0.554],
  ['caladea', 0.554],
  ['aptos', 0.534],
  ['verdana', 0.6362],
  ['tahoma', 0.5464],
  ['trebuchet ms', 0.524],
  ['century gothic', 0.554],
  ['arial narrow', 0.456],
  ['consolas', 0.5498],
]);
function columnDigitWidth(family = '', points = 11) {
  const advance = digitAdvances.get(family.trim().toLowerCase()) ?? 1038 / 2048;
  const size = Number.isFinite(points) && points > 0 ? points : 11;
  return Math.max(1, Math.round(advance * size * (4 / 3)));
}
const isSpreadsheetTag = (uri) =>
  !uri ||
  uri === 'http://schemas.openxmlformats.org/spreadsheetml/2006/main' ||
  uri === 'http://purl.oclc.org/ooxml/spreadsheetml/main';
function omitPhoneticRuns(xml, maxDepth = Infinity) {
  if (!xml.includes('rPh')) return xml;
  const parser = xmlParser();
  let kept = '';
  let offset = 0;
  let depth = 0;
  let runDepth = 0;
  parser.on('opentag', (tag) => {
    if (++depth > maxDepth) refuse('workbook-xml-nesting');
    if (runDepth || tag.local !== 'rPh' || !isSpreadsheetTag(tag.uri)) return;
    runDepth = depth;
    kept += xml.slice(offset, xml.lastIndexOf('<', parser.position - 1));
  });
  parser.on('closetag', () => {
    if (depth-- !== runDepth) return;
    runDepth = 0;
    offset = parser.position;
  });
  parser.write(xml).close();
  return kept + xml.slice(offset);
}
const cellGraphemes = new Intl.Segmenter(undefined, { granularity: 'grapheme' });
function boundedWorksheet(xml, strings, budget) {
  xml = omitPhoneticRuns(xml, 64);
  const parser = xmlParser();
  const rows = new Map();
  const rowTags = new Map();
  const metadataAttributes = new Map();
  let dataStart = 0;
  let dataEnd = 0;
  let emptyData = false;
  let depth = 0;
  let row = 0;
  let explicitRow = false;
  let rowTag = '';
  let column = 0;
  let maxRow = 0;
  let maxColumn = 0;
  let cells = new Map();
  let cell = null;
  let truncated = false;
  const coordinate = (ref) => {
    const match = /^([A-Z]{1,3})([1-9]\d{0,6})$/.exec(ref);
    if (!match) refuse('workbook-cell-coordinates');
    let col = 0;
    for (const letter of match[1]) col = col * 26 + letter.charCodeAt(0) - 64;
    const line = Number(match[2]);
    if (col > 16384 || line > 1048576) refuse('workbook-dimensions');
    return { col, line };
  };
  parser.on('opentag', (tag) => {
    depth++;
    if (depth > 64) refuse('workbook-xml-nesting');
    if (!isSpreadsheetTag(tag.uri)) return;
    if (
      (tag.local === 'row' && depth !== 3) ||
      (tag.local === 'c' && depth !== 4) ||
      ((tag.local === 'dimension' || tag.local === 'sheetData') && depth !== 2)
    )
      refuse('workbook-structure');
    const attribute = (name) => tag.attributes[name]?.value;
    if (['dimension', 'mergeCell', 'col'].includes(tag.local))
      metadataAttributes.set(xml.slice(xml.lastIndexOf('<', parser.position - 1), parser.position), {
        ref: attribute('ref'),
        min: attribute('min'),
        max: attribute('max'),
        hidden: attribute('hidden'),
      });
    if (depth === 2 && tag.local === 'sheetData') {
      dataStart = parser.position;
      emptyData = tag.isSelfClosing;
    }
    if (depth === 2 && tag.local === 'dimension') {
      for (const ref of (attribute('ref') ?? '').split(':')) coordinate(ref);
    } else if (depth === 3 && tag.local === 'row') {
      explicitRow = attribute('r') !== undefined;
      row = attribute('r') === undefined ? row + 1 : Number(attribute('r'));
      if (!Number.isInteger(row) || row < 1 || row > 1048576)
        refuse('workbook-row-coordinates');
      rowTag = xml.slice(xml.lastIndexOf('<', parser.position - 1), parser.position).replace(/\/>$/, '>');
      column = 0;
      cells = rows.get(row) ?? new Map();
      if (row > WORKBOOK_ROWS) refuse('workbook-too-many-rows');
    } else if (depth === 4 && tag.local === 'c') {
      const ref = attribute('r');
      const position = ref ? coordinate(ref) : { col: column + 1, line: row };
      if (!explicitRow && column === 0) row = position.line;
      column = position.col;
      if (row < 1 || position.line !== row) refuse('workbook-inconsistent-rows');
      if (row > WORKBOOK_ROWS || column > WORKBOOK_COLUMNS) {
        truncated = true;
        return;
      }
      maxRow = Math.max(maxRow, row);
      maxColumn = Math.max(maxColumn, column);
      if (++budget.cells > 2_000_000 || maxRow * maxColumn > 8_000_000)
        refuse('workbook-too-many-cells');
      let letters = '';
      for (let value = column; value > 0; value = Math.floor((value - 1) / 26))
        letters = String.fromCharCode(65 + ((value - 1) % 26)) + letters;
      const style = attribute('s');
      const type = attribute('t');
      if ((style && !/^\d{1,6}$/.test(style)) || (type && !/^[a-zA-Z]+$/.test(type)))
        refuse('workbook-cell-metadata');
      cell = {
        start: parser.position,
        opening: xml
          .slice(xml.lastIndexOf('<', parser.position - 1), parser.position)
          .replace(/\/?>$/, `${ref ? '' : ` r="${letters}${row}"`}>`),
        name: tag.name,
        prefix: tag.prefix ? `${tag.prefix}:` : '',
        selfClosing: tag.isSelfClosing,
        text: '',
        value: '',
        reading: '',
        shared: type === 's',
      };
    }
    if (cell && (tag.local === 't' || tag.local === 'v')) cell.reading = tag.local;
  });
  const readCellText = (chunk) => {
    if (cell?.reading === 't') cell.text += chunk;
    if (cell?.reading === 'v') cell.value += chunk;
  };
  parser.on('text', readCellText);
  parser.on('cdata', readCellText);
  parser.on('closetag', (tag) => {
    if (!isSpreadsheetTag(tag.uri)) {
      depth--;
      return;
    }
    if (depth === 4 && tag.local === 'c' && cell) {
      const end = cell.selfClosing ? cell.start : xml.lastIndexOf('<', parser.position - 1);
      const raw = cell.opening + xml.slice(cell.start, end) + `</${cell.name}>`;
      const shown = cell.shared ? (strings[Number(cell.value)] ?? '') : cell.text || cell.value;
      let limit = Math.min(4096, budget.remaining);
      if (shown.length > limit) limit = cellGraphemes.segment(shown).containing(limit).index;
      const kept = shown.slice(0, limit);
      budget.remaining -= kept.length;
      if (kept.length < shown.length) {
        truncated = true;
        const escape = (s) => s.replaceAll('&', '&amp;').replaceAll('<', '&lt;').replaceAll('>', '&gt;');
        cells.set(
          column,
          cell.opening.replace(/\s+t\s*=\s*(?:"[^"]*"|'[^']*')/, '').replace(/>$/, ' t="inlineStr">') +
            `<${cell.prefix}is><${cell.prefix}t>` +
            escape(kept) +
            `</${cell.prefix}t></${cell.prefix}is></${cell.name}>`,
        );
      } else cells.set(column, raw);
      cell = null;
    } else if (depth === 3 && tag.local === 'row' && row <= WORKBOOK_ROWS) {
      rows.set(row, cells);
      rowTags.set(row, rowTag);
    }
    if (depth === 2 && tag.local === 'sheetData')
      dataEnd = emptyData ? parser.position : xml.lastIndexOf('<', parser.position - 1);
    if (cell?.reading === tag.local) cell.reading = '';
    depth--;
  });
  parser.write(xml).close();
  if (!dataStart) refuse('workbook-no-data');
  const boundRange = (ref) => {
    const [a, b = a] = ref.split(':');
    const first = coordinate(a);
    const last = coordinate(b);
    if (first.col > WORKBOOK_COLUMNS || first.line > WORKBOOK_ROWS) return '';
    let letters = '';
    for (let col = Math.min(WORKBOOK_COLUMNS, last.col); col > 0; col = Math.floor((col - 1) / 26))
      letters = String.fromCharCode(65 + ((col - 1) % 26)) + letters;
    return a + ':' + letters + Math.min(WORKBOOK_ROWS, last.line);
  };
  const metadata = (part) =>
    part.replace(
      /(<((?:\w+:)?(?:dimension|mergeCell|col))\b(?:[^"'<>]|"[^"]*"|'[^']*')*>)(?:\s*<\/\2\s*>)?/g,
      (tag, opening) => {
        const attributes = metadataAttributes.get(opening);
        if (!attributes) return tag;
        const replace = (name, value) => {
          const pattern = new RegExp(`\\s${name}\\s*=\\s*(?:"[^"]*"|'[^']*')`);
          tag = pattern.test(tag)
            ? tag.replace(pattern, ` ${name}="${value}"`)
            : tag.replace(/\/?>/, (end) => ` ${name}="${value}"${end}`);
        };
        if (attributes.ref !== undefined) {
          const bounded = boundRange(attributes.ref);
          if (!bounded) return '';
          replace('ref', bounded);
        }
        if (/<(?:\w+:)?col\b/.test(opening)) {
          const min = Math.max(1, Number(attributes.min ?? 1));
          const hidden = attributes.hidden === '1' || attributes.hidden === 'true';
          const max = Math.min(hidden ? 16384 : WORKBOOK_COLUMNS, Number(attributes.max ?? 16384));
          if (!Number.isInteger(min) || !Number.isInteger(max) || min > max) return '';
          replace('min', String(min));
          replace('max', String(max));
        }
        return tag;
      },
    );
  return {
    xml: emptyData
      ? metadata(xml)
      : `${metadata(xml.slice(0, dataStart))}${[...rows]
          .sort(([a], [b]) => a - b)
          .map(
            ([line, values]) =>
              `${rowTags.get(line) ?? `<row r="${line}">`}${[...values]
                .sort(([a], [b]) => a - b)
                .map(([, value]) => value)
                .join('')}</${/^<([^\s>]+)/.exec(rowTags.get(line) ?? '<row>')[1]}>`,
          )
          .join('')}${metadata(xml.slice(dataEnd))}`,
    truncated,
  };
}
function workbookColumnDigitWidth(xml) {
  const blocks = new Set();
  const fonts = [];
  let fontId;
  let section;
  const parser = xmlParser();
  let depth = 0;
  parser.on('opentag', (tag) => {
    if (++depth > 64) refuse('workbook-xml-nesting');
    if (depth === 2) {
      section = tag.local;
      if (['numFmts', 'cellStyleXfs', 'cellXfs'].includes(section)) {
        if (blocks.has(section)) refuse('workbook-duplicate-styles');
        blocks.add(section);
      }
    }
    if (section === 'fonts') {
      if (depth === 3 && tag.local === 'font') fonts.push({});
      const font = fonts.at(-1);
      if (depth === 4 && font) {
        const value = tag.attributes.val?.value;
        if (tag.local === 'name' && value !== undefined)
          font.family = value.replace(/_x([a-f0-9]{4})_/gi, (_, code) =>
            String.fromCharCode(Number.parseInt(code, 16)),
          );
        if (tag.local === 'sz') font.points = Number(value);
      }
    }
    if (depth === 3 && section === 'cellXfs' && tag.local === 'xf' && fontId === undefined) {
      const apply = tag.attributes.applyFont?.value;
      fontId =
        apply === undefined || ['1', 'true', 'on'].includes(apply) ? Number(tag.attributes.fontId?.value) : 0;
    }
  });
  parser.on('closetag', () => {
    depth--;
  });
  parser.write(xml).close();
  const font = fonts[fontId ?? 0] ?? fonts[0];
  return columnDigitWidth(font?.family, font?.points);
}
function boundWorkbook(archive) {
  const paths = new Map();
  const otherSheets = new Set();
  let sharedPath = 'xl/sharedStrings.xml';
  let stylesPath = 'xl/styles.xml';
  let themePath = 'xl/theme/theme1.xml';
  const relationships = xmlParser();
  relationships.on('opentag', (tag) => {
    if (tag.local !== 'Relationship') return;
    const type = tag.attributes.Type?.value;
    const target = tag.attributes.Target?.value ?? '';
    const segments = target.startsWith('/') ? [] : ['xl'];
    for (const segment of target.split('/')) {
      if (segment === '..') segments.pop();
      else if (segment && segment !== '.') segments.push(segment);
    }
    const external = tag.attributes.TargetMode?.value.toLowerCase() === 'external';
    const path = external && type?.endsWith('/worksheet') ? '' : segments.join('/');
    if (type?.endsWith('/worksheet')) paths.set(tag.attributes.Id?.value ?? '', path);
    else if (/\/(?:chartsheet|dialogsheet|xlMacrosheet|xlIntlMacrosheet)$/.test(type ?? ''))
      otherSheets.add(tag.attributes.Id?.value ?? '');
    if (type?.endsWith('/sharedStrings')) sharedPath = path;
    if (type?.endsWith('/styles')) stylesPath = path;
    if (type?.endsWith('/theme')) themePath = path;
  });
  relationships.write(partText(archive, 'xl/_rels/workbook.xml.rels')).close();
  const sheetPaths = [];
  const workbook = xmlParser();
  workbook.on('opentag', (tag) => {
    if (tag.local !== 'sheet') return;
    const id = Object.values(tag.attributes).find((attribute) => attribute.local === 'id')?.value;
    if (otherSheets.has(id ?? '')) return;
    const path = paths.get(id ?? '');
    if (!path || sheetPaths.length === 100) refuse('workbook-sheet-count');
    sheetPaths.push(path);
  });
  workbook.write(partText(archive, 'xl/workbook.xml')).close();
  const theme = partText(archive, themePath);
  const typeface = (font, fallback) =>
    new RegExp(
      `<(?:[\\w.-]+:)?${font}\\b[^>]*>\\s*<(?:[\\w.-]+:)?latin\\b[^>]*\\btypeface\\s*=\\s*["']([^"']+)["']`,
    ).exec(theme)?.[1] ?? fallback;
  const themeFonts = {
    major: typeface('majorFont', 'Calibri Light'),
    minor: typeface('minorFont', 'Calibri'),
  };
  const styles = partText(archive, stylesPath);
  const digitWidth = styles ? workbookColumnDigitWidth(styles) : columnDigitWidth();
  const strings = [];
  const shared = omitPhoneticRuns(partText(archive, sharedPath));
  if (shared) {
    archive.set(sharedPath, shared);
    const parser = xmlParser();
    let text = '';
    let reading = false;
    parser.on('opentag', (tag) => {
      if (tag.local === 'si') text = '';
      if (tag.local === 't') reading = true;
    });
    const readSharedText = (chunk) => {
      if (reading) text += chunk;
    };
    parser.on('text', readSharedText);
    parser.on('cdata', readSharedText);
    parser.on('closetag', (tag) => {
      if (tag.local === 't') reading = false;
      if (tag.local === 'si') strings.push(text);
    });
    parser.write(shared).close();
  }
  const budget = { remaining: 1024 * 1024, cells: 0 };
  let truncated = false;
  for (const path of new Set(sheetPaths)) {
    if (!archive.has(path)) refuse('workbook-missing-sheet');
    const sheet = boundedWorksheet(partText(archive, path), strings, budget);
    archive.set(path, sheet.xml);
    truncated ||= sheet.truncated;
  }
  return {
    truncated,
    view: { themeFonts, digitWidth },
  };
}
