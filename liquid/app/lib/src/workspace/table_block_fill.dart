part of 'table_block.dart';

typedef _FillOffer = ({BridgeFill fill, bool wrote, (int, int) edits});

extension _TableBlockFill on _TableBlockState {
  Future<BridgeFill> _fillFrom(
    _Picked from,
    int rows, {
    bool repeat = false,
  }) async {
    final CellRange(:top, :bottom, :left, :right) = from.range;
    final last = (_rows.count ?? 0) - 1;
    final up = rows < 0;
    final first = up ? math.max(0, top + rows) : bottom + 1;
    final end = up ? top : math.min(last, bottom + rows) + 1;
    final onto = end > first
        ? await _rows.ids(first, end - first)
        : const <BridgeRowId>[];
    return BridgeFill(
      from: await _cellsIn(from),
      onto: _rangeOver(up ? [...onto.reversed] : onto, left, right).rows,
      added: up || _overTables || _grouping != null
          ? 0
          : math.max(0, bottom + rows - math.max(last, bottom)),
      up: up,
      repeat: repeat,
      values: _newRowCells(),
    );
  }

  Future<void> _fillRows(
    CellRange from,
    int rows, {
    BridgeFill? seen,
    bool repeat = false,
  }) async {
    final picked = _picked(from);
    try {
      await _state.settled;
      final fill = seen ?? await _fillFrom(picked, rows, repeat: repeat);
      if (fill.onto.isEmpty && fill.added == 0) return;
      final whole = rows < 0
          ? CellRange(from.top + rows, from.left, from.bottom, from.right)
          : CellRange(from.top, from.left, from.bottom + rows, from.right);
      final filled = await _writeFill(fill, whole);
      if (!repeat && (filled?.continues ?? false)) {
        _offer(fill, wrote: filled!.wrote);
      }
    } on Object catch (error) {
      _state.report('Liquid did not fill the cells: $error');
    }
  }

  String _filledText(int field, BridgeFilledCell filled) {
    if (field >= _fields.length) return filled.text;
    final days = shownDays(_cells.days);
    final column = _fields[field];
    final shown = cellPlainText(column, filled.cell, _cells.numbers, days);
    return shown.isEmpty ? filled.text : shown;
  }

  (int, int) get _editsSeen => (_state.edits.value, _state.revised);

  void _offer(BridgeFill fill, {required bool wrote}) {
    if (!mounted) return;
    final edits = _editsSeen;
    _update(() => _fillOffer = (fill: fill, wrote: wrote, edits: edits));
  }

  Future<({bool wrote, bool continues})?> _writeFill(
    BridgeFill fill,
    CellRange whole,
  ) async {
    final done = await _answered(
      'Fill',
      (answers) => _state.workspace.fillCells(
        fill: fill,
        region: _region,
        answers: answers,
      ),
    );
    if (done == null || !mounted) return null;
    final wrote = done.report?.applied != null;
    final fields = _fields.sublist(whole.left, whole.right + 1);
    final wide = fields.where((field) => _fills(field.kind)).length;
    final cells = (fill.onto.length + fill.added) * wide;
    _undoable('Filled ${counted(cells, 'cell')}', wrote: wrote);
    await _selectWritten(whole);
    return (wrote: wrote, continues: done.continues);
  }

  static bool _fills(BridgeFieldKind kind) => switch (kind) {
    .formula || .id || .button || .agent => false,
    _ => true,
  };

  Future<void> _fillOtherwise(bool repeat) async {
    final offer = _fillOffer;
    final whole = _range.range;
    if (offer == null || whole == null || offer.fill.repeat == repeat) return;
    if (_state.revising) return;
    if (offer.edits != _editsSeen) {
      return _update(() => _fillOffer = null);
    }
    final BridgeFill(:from, :onto, :added, :up, :values) = offer.fill;
    final fill = BridgeFill(
      from: from,
      onto: onto,
      added: added,
      up: up,
      repeat: repeat,
      values: values,
    );
    try {
      if (offer.wrote) await _state.undo();
      final filled = await _writeFill(fill, whole);
      if (filled != null) _offer(fill, wrote: filled.wrote);
    } on Object catch (error) {
      _state.report('Liquid did not fill the cells: $error');
    }
  }

  Future<void> _fillDown() async {
    final range = _range.range;
    if (range == null) return;
    final CellRange(:top, :left, :right, :height) = range;
    if (height == 1 && top == 0) return;
    final from = height > 1 ? top : top - 1;
    await _fillRows(
      CellRange(from, left, from, right),
      math.max(1, height - 1),
      repeat: true,
    );
  }

  void _fillToEnd() {
    final range = _range.range;
    final last = (_rows.count ?? 0) - 1;
    if (range == null || range.bottom >= last) return;
    unawaited(_fillRows(range, last - range.bottom));
  }

  void _fillChanged() {
    if (!mounted) return;
    _fill.dragging && _fill.last != null
        ? _fillTipShown.show()
        : _fillTipShown.hide();
    _update(() {});
  }

  void _fillStart(Offset at) {
    final range = _range.range;
    if (range == null) return;
    _fillPicked = _picked(range);
    _fill.start(range);
    _dragged = _fillTo;
  }

  void _fillTo(Offset at) {
    final local = _inRows(at);
    if (local == null) return;
    final count = _rows.count ?? 0;
    final open = _rows.lines == null && !_overTables;
    final row = _rowNear(math.max(0, _lineAt(local.dy)));
    final view = _down.position.viewportDimension;
    _fill.to(open ? row : math.min(row, count - 1), at, (
      _rowNear(_lineAt(0)),
      math.max(0, _rowNear(_lineAt(view - 1))),
    ));
  }

  DragPart get _fillDrag => (
    start: _fillStart,
    move: _dragMoved,
    end: () {
      _dragEnded();
      _fill.drop();
    },
    cancel: () {
      _dragEnded();
      _fill.cancel();
    },
  );

  Widget _filledCell(BridgeField column, int row, int field) => Align(
    alignment: switch (column.kind) {
      .number || .formula => .centerRight,
      _ => .centerLeft,
    },
    child: cellText(
      _fill.at(row, field) ?? '',
      style: compactStyle(context.ws.textFaint),
    ),
  );

  Widget _fillTip(BuildContext context) {
    final (at, last) = (_fill.pointer, _fill.last);
    final overlay = Overlay.of(context).context.findRenderObject();
    if (at == null || last == null || overlay is! RenderBox) {
      return const SizedBox.shrink();
    }
    final place = overlay.globalToLocal(at);
    return Positioned(
      left: place.dx + WsMetrics.space4,
      top: place.dy + WsMetrics.space3,
      child: IgnorePointer(
        child: FloatingPanel(
          constraints: const BoxConstraints(maxWidth: 320),
          padding: const .symmetric(
            horizontal: WsMetrics.space3,
            vertical: WsMetrics.space1,
          ),
          child: Text(
            last,
            key: const Key('fill tip'),
            maxLines: 1,
            overflow: .ellipsis,
            style: compactStyle(context.ws.text),
          ),
        ),
      ),
    );
  }
}
