import {
  cellAtPoint,
  extendTo,
  normalizeRange,
  parseHyperlinkLocation,
  safeExternalHyperlink,
  selectionKeyReducer,
} from '@betteroffice/xlsx/headless';
import { externalUrl } from '../../previews/external_url.js';
import {
  columnName,
  contains,
  coverMerges,
  extendSelection,
  lastCell,
  selectCell,
  settleMerges,
  skipHidden,
} from './sheet_cells.js';
import { headerHeight, paintCells, paintHeaders, paintSelection, shiftGrid } from './sheet_paint.js';
import { bufferedViewport, cachedViewport, retainCachedViewport } from './sheet_viewport.js';
import { SupersededError } from './worker_calls.js';
const element = (name, attributes = {}, ...children) => {
  const made = document.createElement(name);
  for (const [key, value] of Object.entries(attributes)) made.setAttribute(key, value);
  made.append(...children);
  return made;
};
export function openGrid({ engine, layout, initialCell, initialSelection, focused, onNavigate, tell }) {
  const target = element('canvas');
  const columns = element('div', { class: 'column-heads' });
  const rows = element('div', { class: 'row-heads' });
  const space = element('div', { class: 'space', 'aria-hidden': 'true' });
  const reader = element('div', { class: 'spoken' });
  const root = element(
    'div',
    {
      class: 'grid',
      dir: 'ltr',
      tabindex: '0',
      role: 'grid',
      'aria-keyshortcuts': 'Space Shift+Space',
      'aria-label': layout.info.sheetNames[layout.info.activeSheet],
      'aria-readonly': 'true',
      'aria-multiselectable': 'true',
      'aria-rowcount': lastCell.row + 1,
      'aria-colcount': lastCell.col + 1,
    },
    space,
    element('div', { class: 'pinned', 'aria-hidden': 'true' }, target, columns, rows),
    reader,
  );
  const notice = element('div', { class: 'notice', role: 'status' });
  const view = element('div', { class: 'sheet' }, root, notice);
  const say = (text) => {
    notice.textContent = text;
  };
  const describe = (top, left, cells) =>
    reader.replaceChildren(
      ...cells.map((row, r) =>
        element(
          'div',
          { role: 'row', 'aria-rowindex': top + r + 1 },
          ...row.map((text, c) =>
            element(
              'span',
              {
                role: 'gridcell',
                id: `office-cell-${top + r}-${left + c}`,
                'aria-colindex': left + c + 1,
                'aria-label': `${columnName(left + c)}${top + r + 1}`,
              },
              text,
            ),
          ),
        ),
      ),
    );
  document.body.replaceChildren(view);
  const context = target.getContext('2d');
  const controller = new AbortController();
  let info = layout.info;
  let chartWidth = layout.chartWidth;
  let chartHeight = layout.chartHeight;
  const sheet = info.activeSheet;
  const frozen = { rows: info.frozenRows, cols: info.frozenCols };
  const headers = { width: 44, height: headerHeight };
  let painted;
  let grid;
  let raf = 0;
  let requested = '';
  let sent = 0;
  let received = 0;
  let drag = false;
  let resizing;
  let resizingPending = false;
  let header;
  let pressed;
  let end;
  let left = info.initialScrollX;
  let top = info.initialScrollY;
  let drawn = { x: left, y: top };
  let reachX = 0;
  let reachY = 0;
  let readController;
  let revealController;
  const at = (cell) => selectCell(cell, layout.merges, layout.hidden);
  let selection = initialCell ? at(initialCell) : (initialSelection ?? at({ row: 0, col: 0 }));
  const range = () => coverMerges(normalizeRange(selection), layout.merges);
  const extend = (from, cell) => extendSelection(from, cell, layout.merges);
  const schedule = () => {
    if (raf || controller.signal.aborted) return;
    raf = requestAnimationFrame(() => {
      raf = 0;
      paint();
    });
  };
  const resizeArea = () => {
    const width = Math.min(
      (end?.x ?? Infinity) + (painted?.frame.frozen.width ?? 0),
      Math.max(info.contentWidth, chartWidth, reachX, left + root.clientWidth) + root.clientWidth,
    );
    const height = Math.min(
      (end?.y ?? Infinity) + (painted?.frame.frozen.height ?? 0),
      Math.max(info.contentHeight, chartHeight, reachY, top + root.clientHeight) + root.clientHeight,
    );
    space.style.width = `${headers.width + width}px`;
    space.style.height = `${headers.height + height}px`;
  };
  const paint = () => {
    const ratio = window.devicePixelRatio || 1;
    const width = root.clientWidth;
    const height = root.clientHeight;
    const size = { width: width - headers.width, height: height - headers.height };
    if (size.width <= 0 || size.height <= 0) return;
    columns.style.width = `${size.width}px`;
    rows.style.height = `${size.height}px`;
    left = root.scrollLeft;
    top = root.scrollTop;
    resizeArea();
    const viewport = { x: left, y: top, ...size };
    drawn = painted ? cachedViewport(painted.frame.viewport, viewport) : viewport;
    const input = {
      sheet,
      x: left,
      y: top,
      ...size,
      ratio,
      offset: { x: 0, y: 0 },
      wider: bufferedViewport(viewport),
    };
    const key = JSON.stringify(input);
    const needsFrame =
      !painted ||
      requested === '' ||
      drawn.x !== left ||
      drawn.y !== top ||
      painted.request.width !== size.width ||
      painted.request.height !== size.height ||
      painted.request.ratio !== ratio;
    if (needsFrame && key !== requested) {
      requested = key;
      sent += 1;
      const order = sent;
      void engine
        .call('frame', input, { key: 'frame', signal: controller.signal })
        .then((reply) => {
          if (order < received || controller.signal.aborted) {
            reply?.bitmap.close();
            return;
          }
          received = order;
          if (!reply) {
            if (requested === key) requested = '';
            say('These cells could not be drawn. Try scrolling to another area.');
            return;
          }
          if (
            painted &&
            retainCachedViewport(painted.frame.viewport, reply.viewport, {
              x: root.scrollLeft,
              y: root.scrollTop,
              width: root.clientWidth - headers.width,
              height: root.clientHeight - headers.height,
            })
          ) {
            reply.bitmap.close();
            if (requested === key) requested = JSON.stringify(painted.request);
            return;
          }
          say('');
          painted?.frame.bitmap.close();
          painted = { request: input, frame: reply };
          end = reply.end;
          schedule();
        })
        .catch((cause) => {
          if (!(cause instanceof SupersededError) && !controller.signal.aborted) {
            if (requested === key) requested = '';
            say('These cells could not be drawn.');
          }
        });
    }
    if (target.width !== Math.round(width * ratio) || target.height !== Math.round(height * ratio)) {
      target.width = Math.round(width * ratio);
      target.height = Math.round(height * ratio);
      target.style.width = `${width}px`;
      target.style.height = `${height}px`;
    }
    if (!painted) {
      context.fillStyle = '#fff';
      context.fillRect(0, 0, target.width, target.height);
      return;
    }
    paintCells(context, painted, { ratio, headers, ...drawn, ...size });
    grid =
      painted.frame.grid &&
      shiftGrid(painted.frame.grid, frozen, painted.frame.frozen, {
        x: painted.frame.viewport.x - drawn.x,
        y: painted.frame.viewport.y - drawn.y,
      });
    if (!grid) return;
    const anchor = selection.anchor;
    paintSelection(context, {
      grid,
      ratio,
      headers,
      ...size,
      range: range(),
      active: coverMerges(
        { top: anchor.row, left: anchor.col, bottom: anchor.row, right: anchor.col },
        layout.merges,
      ),
    });
    paintHeaders(context, { grid, ratio, headers, width, height, selected: range() });
    if (resizing) {
      const edge = resizing.edge + resizing.delta;
      context.save();
      context.setTransform(ratio, 0, 0, ratio, 0, 0);
      context.strokeStyle = '#217346';
      context.lineWidth = 1;
      context.setLineDash([4, 3]);
      context.beginPath();
      if (resizing.axis === 'column') {
        context.moveTo(edge + headers.width, 0);
        context.lineTo(edge + headers.width, height);
      } else {
        context.moveTo(0, edge + headers.height);
        context.lineTo(width, edge + headers.height);
      }
      context.stroke();
      context.restore();
    }
  };
  const read = () => {
    const focus = selection.focus;
    root.setAttribute('aria-activedescendant', `office-cell-${focus.row}-${focus.col}`);
    readController?.abort();
    readController = new AbortController();
    const top = Math.max(0, focus.row - 5);
    const left = Math.max(0, focus.col - 3);
    const range = {
      top,
      left,
      bottom: Math.min(lastCell.row, top + 10),
      right: Math.min(lastCell.col, left + 6),
    };
    void engine
      .call('cells', { sheet, range }, { key: 'reader', signal: readController.signal })
      .then((rows) => {
        if (!controller.signal.aborted) describe(top, left, rows);
      })
      .catch(() => undefined);
  };
  const select = (next) => {
    revealController?.abort();
    selection = next;
    read();
    schedule();
  };
  const reveal = () => {
    const cell = selection.focus;
    const revealing = new AbortController();
    revealController = revealing;
    void engine
      .call('position', { sheet, cell }, { key: 'position', signal: revealing.signal })
      .then((position) => {
        if (!position || revealing.signal.aborted) return;
        const panes = painted?.frame.frozen ?? { width: 0, height: 0 };
        const place = (start, next, current, visible) =>
          start < current ? start : next > current + visible ? next - visible : current;
        const x =
          cell.col < info.frozenCols
            ? left
            : place(position.start.x, position.next.x, left, root.clientWidth - headers.width - panes.width);
        const y =
          cell.row < info.frozenRows
            ? top
            : place(
                position.start.y,
                position.next.y,
                top,
                root.clientHeight - headers.height - panes.height,
              );
        reachX = Math.max(reachX, x + root.clientWidth);
        reachY = Math.max(reachY, y + root.clientHeight);
        resizeArea();
        root.scrollTo({ left: Math.max(0, x), top: Math.max(0, y) });
        schedule();
      })
      .catch(() => undefined);
  };
  const hit = (event) => {
    if (!grid) return;
    const rect = target.getBoundingClientRect();
    const x = event.clientX - rect.left - headers.width;
    const y = event.clientY - rect.top - headers.height;
    const frame = painted?.frame;
    if (
      frame &&
      ((x >= frame.frozen.width && x < frame.frozen.width + frame.viewport.x - drawn.x) ||
        (y >= frame.frozen.height && y < frame.frozen.height + frame.viewport.y - drawn.y))
    )
      return;
    const cell = cellAtPoint(
      grid,
      Math.max(0, Math.min(x, root.clientWidth - headers.width - 1)),
      Math.max(0, Math.min(y, root.clientHeight - headers.height - 1)),
    );
    return cell ? { cell, x, y } : undefined;
  };
  const resizeHit = (event) => {
    if (!grid || resizingPending) return;
    const rect = target.getBoundingClientRect();
    const x = event.clientX - rect.left - headers.width;
    const y = event.clientY - rect.top - headers.height;
    const axis = x >= 0 && y < 0 ? 'column' : y >= 0 && x < 0 ? 'row' : undefined;
    if (!axis) return;
    const offsets = axis === 'column' ? grid.colOffsets : grid.rowOffsets;
    const indices = axis === 'column' ? grid.colIndices : grid.rowIndices;
    const start = axis === 'column' ? grid.startCol : grid.startRow;
    const point = axis === 'column' ? x : y;
    for (let i = 1; i < offsets.length; i++) {
      const edge = offsets[i];
      const size = edge - offsets[i - 1];
      if (edge > 0 && size > 0 && Math.abs(point - edge) <= 4)
        return {
          axis,
          pointerId: event.pointerId,
          pointerType: event.pointerType,
          index: indices?.[i - 1] ?? start + i - 1,
          start: axis === 'column' ? event.clientX : event.clientY,
          delta: 0,
          edge,
        };
    }
  };
  const pointerDown = (event) => {
    if (event.button !== 0 || resizingPending || resizing) return;
    const rect = target.getBoundingClientRect();
    if (event.clientX >= rect.left + root.clientWidth || event.clientY >= rect.top + root.clientHeight)
      return;
    const track = resizeHit(event);
    if (track) {
      event.preventDefault();
      root.focus({ preventScroll: true });
      root.setPointerCapture(event.pointerId);
      resizing = track;
      pressed = undefined;
      schedule();
      return;
    }
    const found = hit(event);
    if (!found) return;
    root.focus({ preventScroll: true });
    root.setPointerCapture(event.pointerId);
    drag = true;
    header = found.x < 0 ? (found.y < 0 ? 'all' : 'row') : found.y < 0 ? 'column' : undefined;
    pressed = header || event.shiftKey ? undefined : found.cell;
    if (found.x < 0 && found.y < 0)
      select({ anchor: { row: lastCell.row, col: lastCell.col }, focus: { row: 0, col: 0 } });
    else if (found.x < 0)
      select({
        anchor: { row: found.cell.row, col: lastCell.col },
        focus: { row: found.cell.row, col: 0 },
      });
    else if (found.y < 0)
      select({
        anchor: { row: lastCell.row, col: found.cell.col },
        focus: { row: 0, col: found.cell.col },
      });
    else select(event.shiftKey ? extend(selection, found.cell) : at(found.cell));
  };
  const pointerMove = (event) => {
    if (resizing) {
      if (event.pointerId !== resizing.pointerId) return;
      const point = resizing.axis === 'column' ? event.clientX : event.clientY;
      resizing.delta = Math.round(point - resizing.start);
      schedule();
      return;
    }
    const hovered = resizeHit(event);
    root.style.cursor = hovered ? (hovered.axis === 'column' ? 'col-resize' : 'row-resize') : '';
    if (!drag) return;
    const found = hit(event);
    if (found && header !== 'all')
      select(
        (header ? extendTo : extend)(selection, {
          row: header === 'column' ? 0 : found.cell.row,
          col: header === 'row' ? 0 : found.cell.col,
        }),
      );
  };
  const followLink = (selected) => {
    const merge = layout.merges.find((item) => contains(item, selected));
    const cell = merge ? { row: merge.top, col: merge.left } : selected;
    const link =
      painted?.frame.hyperlinks.find((item) => contains(item, cell)) ??
      layout.hyperlinks.find((item) => contains(item, cell));
    if (!link) return;
    const url = safeExternalHyperlink(link);
    const safe = url && externalUrl(url);
    if (safe) {
      tell({ type: 'link', url: safe });
      return true;
    }
    const internal = link.location && parseHyperlinkLocation(link.location, info.sheetNames[sheet] ?? '');
    if (!internal) return;
    if (internal.sheetName.toLowerCase() !== (info.sheetNames[sheet] ?? '').toLowerCase())
      onNavigate(internal.sheetName, { row: internal.row, col: internal.col });
    else {
      select(at({ row: internal.row, col: internal.col }));
      reveal();
    }
    return true;
  };
  const pointerUp = (event) => {
    if (resizing) {
      if (event.pointerId !== resizing.pointerId) return;
      const track = resizing;
      resizing = undefined;
      root.style.cursor = '';
      root.releasePointerCapture(event.pointerId);
      schedule();
      if (track.delta === 0) return;
      resizingPending = true;
      say('Resizing preview...');
      void engine
        .call(
          'resize',
          { sheet, axis: track.axis, index: track.index, delta: track.delta },
          { signal: controller.signal },
        )
        .then((nextLayout) => {
          if (controller.signal.aborted) return;
          info = nextLayout.info;
          chartWidth = nextLayout.chartWidth;
          chartHeight = nextLayout.chartHeight;
          painted?.frame.bitmap.close();
          painted = undefined;
          grid = undefined;
          sent += 1;
          received = sent;
          requested = '';
          end = undefined;
          schedule();
        })
        .catch(() => {
          if (!controller.signal.aborted) say('This row or column could not be resized.');
        })
        .finally(() => {
          resizingPending = false;
        });
      return;
    }
    drag = false;
    const start = pressed;
    pressed = undefined;
    const found = hit(event);
    if (!found || !start || found.cell.row !== start.row || found.cell.col !== start.col) return;
    followLink(found.cell);
  };
  const copy = () => {
    const used = layout.used;
    const selected = range();
    const clipped = {
      ...selected,
      bottom: Math.min(selected.bottom, Math.max(selected.top, used?.bottom ?? 0)),
      right: Math.min(selected.right, Math.max(selected.left, used?.right ?? 0)),
    };
    if ((clipped.bottom - clipped.top + 1) * (clipped.right - clipped.left + 1) > 200_000) {
      say('Select fewer than 200,000 cells to copy.');
      return;
    }
    void engine
      .call('copy', { sheet, range: clipped }, { signal: controller.signal })
      .then((text) => {
        if (text === undefined) throw new Error('No cells');
        if (text.length > 4 * 1024 * 1024) return say('Select fewer cells to copy.');
        return tell({ type: 'copy', text });
      })
      .catch(() => {
        if (!controller.signal.aborted) say('The selected cells could not be copied.');
      });
  };
  const key = (event) => {
    if (event.key === 'Escape' && (resizing || event.repeat)) {
      event.preventDefault();
      event.stopPropagation();
      if (!resizing) return;
      root.releasePointerCapture(resizing.pointerId);
      resizing = undefined;
      root.style.cursor = '';
      schedule();
      return;
    }
    if (event.key === 'Tab' || event.altKey || event.isComposing) return;
    const command = event.ctrlKey || event.metaKey;
    if (
      event.key === 'Enter' &&
      !command &&
      !event.shiftKey &&
      !event.repeat &&
      selection.anchor.row === selection.focus.row &&
      selection.anchor.col === selection.focus.col &&
      followLink(selection.focus)
    ) {
      event.preventDefault();
      return;
    }
    if (command && !event.shiftKey && (event.key.toLowerCase() === 'c' || event.code === 'KeyC')) {
      event.preventDefault();
      copy();
      return;
    }
    const action = selectionKeyReducer(selection, event, {
      rows: Math.max((layout.used?.bottom ?? 0) + 1, selection.focus.row + 1),
      cols: Math.max((layout.used?.right ?? 0) + 1, selection.focus.col + 1),
      rowsPerPage: Math.max(1, Math.floor((root.clientHeight - headerHeight) / 20)),
    });
    if (action.type !== 'move') return;
    event.preventDefault();
    select(
      skipHidden(
        selection.focus,
        settleMerges(selection, action.selection, layout.merges, layout.hidden, !command),
        layout.hidden,
        layout.merges,
      ),
    );
    reveal();
  };
  const cancel = (event) => {
    if (resizing && event.pointerId !== resizing.pointerId) return;
    drag = false;
    pressed = undefined;
    resizing = undefined;
    root.style.cursor = '';
    schedule();
  };
  const leave = () => {
    if (!drag && !resizing) root.style.cursor = '';
  };
  root.addEventListener('scroll', schedule);
  root.addEventListener('keydown', key);
  root.addEventListener('pointerdown', pointerDown);
  root.addEventListener('pointermove', pointerMove);
  root.addEventListener('pointerup', pointerUp);
  root.addEventListener('pointercancel', cancel);
  root.addEventListener('lostpointercapture', cancel);
  root.addEventListener('pointerleave', leave);
  const observer = new ResizeObserver(schedule);
  observer.observe(root);
  window.addEventListener('resize', schedule);
  resizeArea();
  root.scrollTo({ left, top });
  if (initialCell) reveal();
  if (focused) root.focus({ preventScroll: true });
  read();
  schedule();
  return {
    sheet,
    place: () => ({ selection, x: root.scrollLeft, y: root.scrollTop }),
    focused: () => document.activeElement === root,
    close: () => {
      controller.abort();
      readController?.abort();
      revealController?.abort();
      cancelAnimationFrame(raf);
      observer.disconnect();
      window.removeEventListener('resize', schedule);
      painted?.frame.bitmap.close();
    },
  };
}
