'use strict';
const RTF_BYTES = 8 * 1024 * 1024;
const RTF_CHARACTERS = new Map([
  ['~', '\u00a0'],
  ['_', '\u2011'],
  ['-', '\u00ad'],
  ['tab', '\t'],
  ['endash', '–'],
  ['emdash', '—'],
  ['bullet', '•'],
  ['lquote', '‘'],
  ['rquote', '’'],
  ['ldblquote', '“'],
  ['rdblquote', '”'],
  ['enspace', '\u2002'],
  ['emspace', '\u2003'],
  ['qmspace', '\u2005'],
  ['zwbo', '\u200b'],
  ['zwnbo', '\u2060'],
  ['zwnj', '\u200c'],
  ['zwj', '\u200d'],
  ['ltrmark', '\u200e'],
  ['rtlmark', '\u200f'],
]);
const RTF_LIST_BULLETS = new Map([
  [0xf0b7, '\u2022'],
  [0xf0a7, '\u25aa'],
]);
const RTF_UNDERLINE_WORD =
  /^(?:ul|uld|uldash|uldashd|uldashdd|uldb|ulhair|ulhwave|ulldash|ulth|ulthd|ulthdash|ulthdashd|ulthdashdd|ulthldash|ululdbwave|ulw|ulwave)$/;
const RTF_MAC_CYRILLIC = 'x-mac-cyrillic';
const rtfCodePageLabel = (codePage) =>
  ({
    0: 'windows-1252',
    866: 'ibm866',
    65001: 'utf-8',
    932: 'shift_jis',
    936: 'gbk',
    949: 'euc-kr',
    950: 'big5',
    874: 'windows-874',
    10000: 'macintosh',
    10007: RTF_MAC_CYRILLIC,
    20866: 'koi8-r',
    21866: 'koi8-u',
    28591: 'iso-8859-1',
    28592: 'iso-8859-2',
    28593: 'iso-8859-3',
    28594: 'iso-8859-4',
    28595: 'iso-8859-5',
    28596: 'iso-8859-6',
    28597: 'iso-8859-7',
    28598: 'iso-8859-8',
    28599: 'iso-8859-9',
    28603: 'iso-8859-13',
    28605: 'iso-8859-15',
    54936: 'gb18030',
  })[codePage] ?? `windows-${codePage}`;
function openRichText(bytes) {
  const input = new Uint8Array(bytes);
  let source = '';
  for (let offset = 0; offset < input.length; offset += 8192)
    source += String.fromCharCode(...input.subarray(offset, offset + 8192));
  if (!source.startsWith('{\\rtf')) refuse('rtf-invalid');
  let state = {
    skip: false,
    nestedTableProperties: false,
    deleted: false,
    hiddenText: false,
    inTable: false,
    pageBreakBefore: false,
    bold: false,
    italic: false,
    underline: false,
    strike: false,
    script: null,
    uc: 1,
    font: 0,
    fontTable: false,
    fontFile: false,
    listText: false,
    decoder: new TextDecoder('windows-1252'),
  };
  const fontCharsets = new Map();
  const fontCodePages = new Map();
  const symbolFonts = new Set();
  let defaultFont = 0;
  const stack = [];
  let html = '';
  const pages = [];
  let completedLength = 0;
  let notes = '';
  let noteCount = 0;
  let noteDepth;
  let noteParent = '';
  const finishPage = () => {
    if (pages.length >= 500) refuse('rtf-too-many-pages');
    pages.push({
      title: null,
      html: `<p data-rtf-whitespace>${html}</p>${notes && `<hr>${notes}`}`,
    });
    completedLength += html.length;
    html = notes = '';
    nestedRowEnd = -1;
  };
  let nestedRowEnd = -1;
  let run = '';
  let fallback = 0;
  let paragraphStarted = false;
  const startParagraph = () => {
    if (paragraphStarted || noteDepth !== undefined) return;
    paragraphStarted = true;
    if (html && state.pageBreakBefore) finishPage();
  };
  const endParagraph = () => {
    if (noteDepth === undefined) paragraphStarted = false;
  };
  const hidden = () => state.skip || state.deleted || state.hiddenText;
  const lineBreak = () => (state.inTable ? ' ' : '<br>');
  const encoded = new Uint8Array(bytes.byteLength);
  let encodedLength = 0;
  const decodeBytes = () => {
    if (!encodedLength) return;
    const decoder = fontCodePages.get(state.font) ?? fontCharsets.get(state.font) ?? state.decoder;
    const text = decoder.decode(encoded.subarray(0, encodedLength));
    run += escapeHtml(
      decoder.encoding === RTF_MAC_CYRILLIC
        ? text.replaceAll('Ґ', '¢').replaceAll('ґ', '∂').replaceAll('€', '¤')
        : text,
    );
    encodedLength = 0;
  };
  const flush = () => {
    decodeBytes();
    if (completedLength + html.length + run.length > RTF_BYTES)
      refuse('rtf-too-much-content');
    if (!run) return;
    let span = run;
    if (state.bold) span = `<strong>${span}</strong>`;
    if (state.italic) span = `<em>${span}</em>`;
    if (state.underline) span = `<u>${span}</u>`;
    if (state.strike) span = `<s>${span}</s>`;
    if (state.script) span = `<${state.script}>${span}</${state.script}>`;
    html += span;
    run = '';
  };
  const emit = (value, skip = hidden()) => {
    if (fallback > 0) {
      fallback--;
      return;
    }
    if (skip) return;
    startParagraph();
    decodeBytes();
    run += escapeHtml(value);
    if (completedLength + html.length + run.length > RTF_BYTES)
      refuse('rtf-too-much-content');
  };
  const emitByte = (value) => {
    const bullet = state.listText && symbolFonts.has(state.font) && RTF_LIST_BULLETS.get(0xf000 + value);
    if (bullet) emit(bullet);
    else if (fallback > 0) fallback--;
    else if (!hidden()) {
      startParagraph();
      encoded[encodedLength++] = value;
    }
  };
  const nestedTablePropertiesHeader = /[\r\n]*\\\*[\r\n]*\\nesttableprops(?![A-Za-z])/y;
  const keptOptionalDestination = /\*[\r\n]*\\(?:shpinst|footnote)(?![A-Za-z])/y;
  const rtfToken = /[{}]|\\(?:bin(\d+) ?|[^])/g;
  const unicodeHeader = /[\r\n]*\{[\r\n]*\\\*[\r\n]*\\ud(?![A-Za-z]|-?\d) ?/y;
  const macroButtonHeader = /^ *MACROBUTTON +[^\s\\{}]+ [ \r\n]*(?![ \r\n])(?=(?:[^\\{}]|\\[^])*\}\})/;
  const unicodeBody = (start) => {
    let depth = 0;
    rtfToken.lastIndex = start;
    for (let token; (token = rtfToken.exec(source)) && (depth || token[0] === '{'); ) {
      if (token[0] === '{') depth++;
      else if (token[1]) rtfToken.lastIndex += Number(token[1]);
      else if (token[0] === '}' && !--depth) {
        unicodeHeader.lastIndex = rtfToken.lastIndex;
        return unicodeHeader.test(source) ? unicodeHeader.lastIndex : undefined;
      }
    }
  };
  const enterGroup = () => {
    if (stack.length > 100) refuse('rtf-too-deep');
    stack.push({ ...state });
  };
  for (let i = 0; i < source.length; ) {
    const char = source[i++];
    if (char === '{') {
      flush();
      fallback = 0;
      enterGroup();
      nestedTablePropertiesHeader.lastIndex = i;
      state.nestedTableProperties = !state.skip && nestedTablePropertiesHeader.test(source);
    } else if (char === '}') {
      flush();
      fallback = 0;
      if (noteDepth === stack.length) {
        notes += `<p data-rtf-whitespace>${html}</p>`;
        completedLength += html.length;
        html = noteParent;
        noteDepth = undefined;
      }
      const parent = stack.pop();
      if (!parent) refuse('rtf-damaged');
      state = parent;
    } else if (char === '\\') {
      const next = source[i];
      if (next === "'") {
        const hex = source.slice(i + 1, i + 3);
        if (!/^[\da-f]{2}$/i.test(hex)) refuse('rtf-byte-escape');
        i += 3;
        emitByte(Number.parseInt(hex, 16));
        continue;
      }
      if (fallback === 0 && !/^uc?-?\d/.test(source.slice(i, i + 4))) flush();
      if (next === '\\' || next === '{' || next === '}') {
        i++;
        emit(next);
        continue;
      }
      if (next === '*') {
        keptOptionalDestination.lastIndex = i;
        if (!keptOptionalDestination.test(source)) state.skip = true;
        i++;
        continue;
      }
      const match = /^([a-z]+)(-?\d+)? ?/i.exec(source.slice(i));
      if (!match) {
        const character = RTF_CHARACTERS.get(next);
        if (character) emit(character);
        else if (next === '\n' || next === '\r') {
          if (fallback > 0) fallback--;
          else if (!hidden()) {
            startParagraph();
            html += lineBreak();
            endParagraph();
          }
        }
        i++;
        continue;
      }
      i += match[0].length;
      const word = match[1];
      const arg = match[2] === undefined ? 1 : Number(match[2]);
      if (word === 'bin') {
        if (!Number.isSafeInteger(arg) || arg < 0 || arg > source.length - i)
          refuse('rtf-binary-data');
        i += arg;
      }
      if (fallback > 0) {
        fallback--;
        continue;
      }
      if (word === 'fonttbl') {
        state.fontTable = true;
        state.skip = true;
      } else if (word === 'deff') state.font = defaultFont = arg;
      else if (word === 'f') {
        state.font = arg;
        if (state.fontTable) {
          fontCharsets.delete(arg);
          fontCodePages.delete(arg);
          symbolFonts.delete(arg);
        }
      } else if (word === 'fcharset' && state.fontTable) {
        const label = {
          0: 'windows-1252',
          77: 'macintosh',
          89: RTF_MAC_CYRILLIC,
          128: 'shift_jis',
          129: 'euc-kr',
          134: 'gbk',
          136: 'big5',
          161: 'windows-1253',
          162: 'windows-1254',
          163: 'windows-1258',
          177: 'windows-1255',
          178: 'windows-1256',
          186: 'windows-1257',
          204: 'windows-1251',
          222: 'windows-874',
          238: 'windows-1250',
          255: 'ibm866',
        }[arg];
        if (label) fontCharsets.set(state.font, new TextDecoder(label, { ignoreBOM: true }));
        else if (arg === 1) fontCharsets.delete(state.font);
        else if (arg === 2) symbolFonts.add(state.font);
      } else if (word === 'fontfile') state.fontFile = true;
      else if (word === 'upr') {
        const body = unicodeBody(i);
        if (body !== undefined) {
          enterGroup();
          i = body;
        }
      } else if (word === 'cpg' && state.fontTable && !state.fontFile) {
        try {
          fontCodePages.set(state.font, new TextDecoder(rtfCodePageLabel(arg), { ignoreBOM: true }));
        } catch {}
      } else if (word === 'fldinst') {
        state.skip = true;
        const button = macroButtonHeader.exec(source.slice(i, i + 4096));
        const field = stack.at(-1);
        if (button && field && !field.skip && !field.deleted && !field.hiddenText) {
          startParagraph();
          decodeBytes();
          state.skip = false;
          i += button[0].length;
        }
      } else if (
        [
          'colortbl',
          'stylesheet',
          'info',
          'pict',
          'object',
          'sp',
          'shprslt',
          'nonesttables',
          'header',
          'headerl',
          'headerr',
          'headerf',
          'footer',
          'footerl',
          'footerr',
          'footerf',
          'filetbl',
          'datastore',
          'themedata',
        ].includes(word)
      )
        state.skip = true;
      else if (word === 'mac') state.decoder = new TextDecoder('macintosh');
      else if (word === 'ansicpg') {
        try {
          state.decoder = new TextDecoder(rtfCodePageLabel(arg), { ignoreBOM: true });
        } catch {
          refuse('rtf-code-page');
        }
      } else if (word === 'b') state.bold = arg !== 0;
      else if (word === 'i') state.italic = arg !== 0;
      else if (RTF_UNDERLINE_WORD.test(word)) state.underline = arg !== 0;
      else if (word === 'ulnone') state.underline = false;
      else if (word === 'strike' || word === 'striked') state.strike = arg !== 0;
      else if (word === 'super') state.script = 'sup';
      else if (word === 'sub') state.script = 'sub';
      else if (word === 'nosupersub') state.script = null;
      else if (word === 'up' || word === 'dn')
        state.script = arg === 0 ? null : word === 'up' ? 'sup' : 'sub';
      else if (word === 'deleted') state.deleted = arg !== 0;
      else if (word === 'v') state.hiddenText = arg !== 0;
      else if (word === 'intbl' || word === 'pard') {
        state.inTable = word === 'intbl';
        if (word === 'pard') state.pageBreakBefore = false;
      } else if (word === 'plain')
        state = {
          ...state,
          deleted: false,
          hiddenText: false,
          bold: false,
          italic: false,
          underline: false,
          strike: false,
          script: null,
          font: defaultFont,
        };
      else if (word === 'uc') state.uc = Math.max(0, arg);
      else if (word === 'listtext' || word === 'pntext') state.listText = true;
      else if (word === 'u') {
        fallback = 0;
        const code = arg < 0 ? arg + 65536 : arg;
        if (code !== 0x2028 && code !== 0x2029)
          emit((state.listText && RTF_LIST_BULLETS.get(code)) || String.fromCharCode(code));
        else if (!hidden()) {
          flush();
          startParagraph();
          html += lineBreak();
          if (arg === 0x2029) endParagraph();
        }
        fallback = state.uc;
      } else if (word === 'footnote') {
        if (hidden() || noteDepth !== undefined) state.skip = true;
        else {
          [noteDepth, noteParent, html] = [stack.length, html, ''];
          state.inTable = false;
        }
      } else if (word === 'chftn' && !hidden()) {
        startParagraph();
        html += `<sup>${noteDepth === undefined ? ++noteCount : noteCount}</sup>`;
      } else if (!hidden() && word === 'page' && noteDepth === undefined) finishPage();
      else if (word === 'pagebb' && noteDepth === undefined) {
        state.pageBreakBefore = arg !== 0;
      } else if (word === 'cell' || word === 'nestcell') emit('\t', state.skip);
      else if (word === 'nestrow' && (!state.skip || state.nestedTableProperties)) {
        html += '<br>';
        nestedRowEnd = html.length;
      } else if (!state.skip && word === 'row') {
        if (nestedRowEnd >= 0 && /^\t*$/.test(html.slice(nestedRowEnd))) html = html.slice(0, nestedRowEnd);
        else html += '<br>';
        nestedRowEnd = -1;
        endParagraph();
      } else if (!hidden() && (word === 'par' || word === 'line')) {
        startParagraph();
        html += lineBreak();
        if (word === 'par') endParagraph();
      } else if (!hidden() && (word === 'sect' || word === 'column' || word === 'page')) {
        if (html && !html.endsWith('<br>')) html += '<br>';
        endParagraph();
      } else {
        const character = RTF_CHARACTERS.get(word);
        if (character) emit(character);
      }
    } else if (char !== '\r' && char !== '\n' && char) emitByte(char.charCodeAt(0));
  }
  if (stack.length) refuse('rtf-damaged');
  flush();
  if (html || notes || !pages.length) finishPage();
  return { type: 'document', navigation: 'page', pages };
}
