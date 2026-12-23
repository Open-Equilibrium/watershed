import { inspectPresentation } from '@betteroffice/pptx';
const scriptRanges = [
  ['hebrew', /[\u0590-\u05FF\uFB1D-\uFB4F]/u],
  ['arabic', /[\u0600-\u06FF\u0750-\u077F\u08A0-\u08FF\uFB50-\uFDFF\uFE70-\uFEFF]/u],
  ['cjk-jp', /[\u3040-\u30FF\u31F0-\u31FF\uFF66-\uFF9F]/u],
  ['cjk-kr', /[\u1100-\u11FF\u3130-\u318F\uAC00-\uD7AF]/u],
];
const hanRange = /[\u3000-\u303F\u3400-\u4DBF\u4E00-\u9FFF\uF900-\uFAFF\uFF00-\uFFEF]/u;
function scripts(text) {
  const found = scriptRanges.flatMap((entry) => (entry[1].test(text) ? [entry[0]] : []));
  return hanRange.test(text) && !found.some((script) => script.startsWith('cjk-'))
    ? [...found, 'cjk-sc']
    : found;
}
export function deckText(bytes, snapshot) {
  try {
    return fromInspection(inspectPresentation(withoutMedia(bytes)));
  } catch {
    return fromSnapshot(snapshot);
  }
}
function fromInspection(inspected) {
  const schemes = (inspected.themes ?? []).flatMap((theme) => theme.theme?.fontScheme ?? []);
  const minor = schemes[0]?.minorFont.latin ?? '';
  const drawings = [inspected.slides, inspected.layouts, inspected.masters].flatMap((parts) =>
    (parts ?? []).flatMap((part) => part.shapes),
  );
  const defaults = (inspected.masters ?? []).flatMap((master) =>
    Object.values(master.textStyles ?? {}).flatMap((levels) =>
      levels.flatMap((level) => (level.defaultRun ? [{ text: '', style: level.defaultRun }] : [])),
    ),
  );
  return summarize(
    [...drawings.flatMap(drawingRuns), ...defaults].flatMap((run) => {
      const family = run.style?.fontFamily;
      if (!schemes.length || (family && !family.startsWith('+mn') && !family.startsWith('+mj'))) return [run];
      return schemes.map((scheme) => ({
        ...run,
        style: {
          ...run.style,
          fontFamily: family?.startsWith('+mj') ? scheme.majorFont.latin : scheme.minorFont.latin,
        },
      }));
    }),
    (family) => (family?.startsWith('+') ? '' : (family ?? '')),
    minor,
    inspected.slides.map((slide) => slide.hidden ?? false),
    (inspected.charts ?? []).flatMap((chart) => chartStrings(chart.chart)).join(''),
  );
}
function withoutMedia(bytes) {
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const end = endOfDirectory(view);
  if (end === undefined) return bytes;
  const count = view.getUint16(end + 10, true);
  const directory = view.getUint32(end + 16, true);
  if (count === 0xffff || directory === 0xffffffff || directory > end) return bytes;
  const entries = readEntries(view, directory, end, count);
  if (!entries || !entries.some((entry) => entry.name.startsWith('ppt/media/'))) return bytes;
  const starts = entries.map((entry) => entry.local).sort((left, right) => left - right);
  const kept = entries
    .filter((entry) => !entry.name.startsWith('ppt/media/'))
    .map((entry) => ({
      entry,
      start: entry.local,
      end: starts.find((start) => start > entry.local) ?? directory,
    }));
  const locals = offsets(kept.map((part) => part.end - part.start));
  const records = offsets(kept.map((part) => part.entry.length));
  const size = locals.at(-1) ?? 0;
  const directorySize = records.at(-1) ?? 0;
  const out = new Uint8Array(size + directorySize + 22);
  const writer = new DataView(out.buffer);
  kept.forEach((part, index) => {
    const local = locals[index] ?? 0;
    const record = size + (records[index] ?? 0);
    out.set(bytes.subarray(part.start, part.end), local);
    out.set(bytes.subarray(part.entry.record, part.entry.record + part.entry.length), record);
    writer.setUint32(record + 42, local, true);
  });
  const tail = size + directorySize;
  out.set(bytes.subarray(end, end + 22), tail);
  writer.setUint16(tail + 8, kept.length, true);
  writer.setUint16(tail + 10, kept.length, true);
  writer.setUint32(tail + 12, directorySize, true);
  writer.setUint32(tail + 16, size, true);
  writer.setUint16(tail + 20, 0, true);
  return out;
}
function offsets(lengths) {
  return lengths.reduce(
    (list, length) => {
      list.push((list.at(-1) ?? 0) + length);
      return list;
    },
    [0],
  );
}
function endOfDirectory(view) {
  const last = view.byteLength - 22;
  const first = Math.max(0, last - 0xffff);
  for (let at = last; at >= first; at--) if (view.getUint32(at, true) === 0x06054b50) return at;
  return undefined;
}
function readEntries(view, directory, end, count) {
  const decoder = new TextDecoder();
  return Array.from({ length: count }).reduce(
    (state) => {
      if (!state || state.at + 46 > end || view.getUint32(state.at, true) !== 0x02014b50) return undefined;
      const nameLength = view.getUint16(state.at + 28, true);
      const length =
        46 + nameLength + view.getUint16(state.at + 30, true) + view.getUint16(state.at + 32, true);
      const local = view.getUint32(state.at + 42, true);
      if (state.at + length > end || local + 30 > directory) return undefined;
      const name = decoder.decode(new Uint8Array(view.buffer, view.byteOffset + state.at + 46, nameLength));
      state.entries.push({ name, record: state.at, length, local });
      return { at: state.at + length, entries: state.entries };
    },
    { at: directory, entries: [] },
  )?.entries;
}
function drawingRuns(drawing) {
  return [
    ...bodyRuns(drawing.text),
    ...(drawing.data?.rows ?? []).flatMap((row) => row.cells.flatMap((cell) => bodyRuns(cell.text))),
    ...(drawing.children ?? []).flatMap(drawingRuns),
  ];
}
function bodyRuns(body) {
  return (body?.paragraphs ?? []).flatMap((paragraph) =>
    paragraph.runs.map((run) => ({
      text: run.text,
      style: {
        fontFamily: run.properties?.fontFamily ?? paragraph.properties?.defaultRun?.fontFamily,
        bold: run.properties?.bold ?? paragraph.properties?.defaultRun?.bold,
        italic: run.properties?.italic ?? paragraph.properties?.defaultRun?.italic,
      },
    })),
  );
}
function fromSnapshot(snapshot) {
  const runs = (drawings) =>
    drawings.flatMap((drawing) => [
      ...drawing.textStories.flatMap((story) =>
        story.paragraphs.flatMap((paragraph) =>
          paragraph.runs.map((run) => ({ text: run.text, style: run.style })),
        ),
      ),
      ...runs(drawing.children),
    ]);
  return summarize(
    snapshot.slides.flatMap((slide) => runs(slide.shapes)),
    (family) => family ?? '',
    '',
    snapshot.slides.map(() => false),
  );
}
function summarize(runs, resolve, theme, hidden, chartText = '') {
  const families = new Map();
  const body = theme.trim().toLowerCase();
  const text = runs.map((run) => run.text).join('');
  runs.forEach((run) => {
    const name = resolve(run.style?.fontFamily).trim();
    if (!name) return;
    const style = { bold: run.style?.bold ?? false, italic: run.style?.italic ?? false };
    const family = families.get(name.toLowerCase()) ?? {
      name,
      weight: 0,
      styles: new Map(),
    };
    family.weight += run.text.length;
    family.styles.set(`${style.bold}|${style.italic}`, style);
    families.set(name.toLowerCase(), family);
  });
  return {
    families: [...families.entries()]
      .sort((left, right) => rank(right, body) - rank(left, body))
      .map((entry) => ({
        name: entry[1].name,
        styles: [...entry[1].styles.values()].sort((left, right) => styleRank(left) - styleRank(right)),
      })),
    scripts: scripts(text + chartText),
    hidden,
  };
}
const undrawnChartKeys = new Set(['font', 'categoryFormula', 'valueFormula']);
function chartStrings(value) {
  if (typeof value === 'string') return [value];
  if (Array.isArray(value)) return value.flatMap(chartStrings);
  if (typeof value !== 'object' || value === null) return [];
  return Object.entries(value).flatMap(([key, entry]) =>
    undrawnChartKeys.has(key) ? [] : chartStrings(entry),
  );
}
function rank(entry, body) {
  return entry[0] === body ? Number.POSITIVE_INFINITY : entry[1].weight;
}
function styleRank(style) {
  return (style.bold ? 1 : 0) + (style.italic ? 2 : 0);
}
