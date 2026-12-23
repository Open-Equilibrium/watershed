import { PreviewError } from './failure.js';
import { openGrid } from './spreadsheet_grid.js';
import { createWorkerClient } from './worker_calls.js';
const UNOPENED = 'This sheet could not be opened.';
export function start({ bytes: source, view, worker, tell }) {
  let engine;
  let tabs = [];
  let grid;
  let layout;
  let switching;
  const show = (next, { target, place, notice = '' } = {}) => {
    const focused = target !== undefined && grid?.focused();
    grid?.close();
    layout = next;
    const kept = place && { ...next.info, initialScrollX: place.x, initialScrollY: place.y };
    grid = openGrid({
      engine,
      layout: kept ? { ...next, info: kept } : next,
      initialCell: target,
      initialSelection: place?.selection,
      focused,
      onNavigate: (name, cell) => {
        const tab = tabs.find((candidate) => candidate.name.toLowerCase() === name.toLowerCase());
        if (tab) select(tab.index, cell);
      },
      tell,
    });
    tell({ type: 'sheets', tabs, active: next.info.activeSheet, notice });
  };
  const open = async (wanted) => {
    switching?.abort();
    switching = undefined;
    engine?.close();
    const own = createWorkerClient(worker());
    engine = own;
    const bytes = source.slice().buffer;
    try {
      const opened = await own.call('open', { bytes, view }, { transfer: [bytes] });
      if (engine !== own) return;
      if (!opened) throw new PreviewError('workbook-no-visible-sheets');
      tabs = opened.tabs;
      let next = opened.layout;
      let { target, notice } = wanted ?? {};
      if (wanted && wanted.sheet !== next.info.activeSheet) {
        const layout = await own.call('show', { sheet: wanted.sheet }).catch(() => undefined);
        if (engine !== own) return;
        if (layout) next = layout;
        else if (own.failed()) return void open({ sheet: next.info.activeSheet, notice: UNOPENED });
        else [target, notice] = [undefined, UNOPENED];
      }
      const place = wanted && !target && grid?.sheet === next.info.activeSheet ? grid.place() : undefined;
      show(next, { target, place, notice });
    } catch (cause) {
      if (engine === own) tell({ type: 'failed', code: cause.code ?? 'office-render' });
    }
  };
  const select = async (sheet, target) => {
    if (!layout) return;
    switching?.abort();
    if (engine.failed()) return void open({ sheet, target });
    if (sheet === layout.info.activeSheet) return;
    const controller = new AbortController();
    switching = controller;
    try {
      const next = await engine.call('show', { sheet }, { signal: controller.signal });
      if (!controller.signal.aborted) show(next, { target });
    } catch {
      if (controller.signal.aborted) return;
      if (engine.failed()) void open({ sheet: layout.info.activeSheet, notice: UNOPENED });
      else tell({ type: 'sheets', tabs, active: layout.info.activeSheet, notice: UNOPENED });
    }
  };
  void open();
  return { select };
}
