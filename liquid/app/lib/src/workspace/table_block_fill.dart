part of 'table_block.dart';

typedef _FillSource = ({_Picked picked, Future<List<BridgeRowId>> ids});
typedef _FillOffer = ({BridgeCellFill fill, bool wrote, (int, int) edits});

extension _TableBlockFill on _TableBlockState {
  Future<CellRange> _placeOf(_Picked picked, List<BridgeRowId> from) async {
    const gone = 'a row or field they come from is gone.';
    final columns = [
      for (final id in picked.fields)
        _fields.indexWhere((field) => field.id == id),
    ];
    if (columns.contains(-1)) throw gone;
    final CellRange(:top, :height) = picked.range;
    Future<List<int?>> places(int start, int count) async {
      final now = await _rows.ids(start, count);
      final at = {
        for (final (index, id) in now.indexed) _keyOf(id): start + index,
      };
      return [for (final id in from) at[_keyOf(id)]];
    }

    var rows = await places(top, height);
    if (rows.contains(null)) {
      rows = await places(0, (_rows.count ?? 0) + _mostPasted);
    }
    if (rows.contains(null)) throw gone;
    return CellRange(
      rows.nonNulls.reduce(math.min),
      columns.reduce(math.min),
      rows.nonNulls.reduce(math.max),
      columns.reduce(math.max),
    );
  }

  Future<({BridgeCellFill fill, CellRange at})> _fillFrom(
    _FillSource source,
    int rows, {
    bool repeat = false,
  }) async {
    final (:picked, :ids) = source;
    final from = await ids;
    final at = await _placeOf(picked, from);
    final CellRange(:top, :bottom) = at;
    final up = rows < 0;
    final first = up ? math.max(0, top + rows) : bottom + 1;
    final onto = await _rows.ids(first, up ? top - first : rows);
    final last = math.max((_rows.count ?? 0) - 1, bottom);
    final fields = _fieldsOf(picked);
    final fill = BridgeCellFill(
      from: _rangeOver(from, fields),
      onto: _rangeOver(up ? [...onto.reversed] : onto, fields).rows,
      added: up || _overTables || _grouping != null
          ? 0
          : math.max(0, math.min(rows - onto.length, bottom + rows - last)),
      up: up,
      repeat: repeat,
      values: _newRowCells(),
    );
    return (fill: fill, at: at);
  }

  Future<void> _fillRows(
    _Picked picked,
    int rows, {
    Future<List<BridgeRowId>>? ids,
    bool repeat = false,
  }) async {
    final seen = _range.range;
    BridgeCellFill? made;
    try {
      final filled = await _writeFill(seen, () async {
        final source = (picked: picked, ids: ids ?? _rowsOf(picked));
        final (:fill, :at) = await _fillFrom(source, rows, repeat: repeat);
        if (fill.onto.isEmpty && fill.added == 0) return null;
        made = fill;
        final whole = rows < 0
            ? CellRange(at.top + rows, at.left, at.bottom, at.right)
            : CellRange(at.top, at.left, at.bottom + rows, at.right);
        return (fill, whole);
      });
      if (made case final fill? when !repeat && (filled?.continues ?? false)) {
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

  void _offer(BridgeCellFill fill, {required bool wrote}) {
    if (!mounted) return;
    final edits = _editsSeen;
    _update(() => _fillOffer = (fill: fill, wrote: wrote, edits: edits));
  }

  Future<({bool wrote, bool continues})?> _writeFill(
    CellRange? seen,
    Future<(BridgeCellFill, CellRange)?> Function() prepare,
  ) async {
    (BridgeCellFill, CellRange)? prepared;
    final done = await _answered('Fill', () async {
      prepared = await prepare();
      final fill = prepared?.$1;
      if (fill == null) return null;
      return (LiquidWorkspace workspace, BridgeAnswers? answers) =>
          workspace.fillCells(fill: fill, region: _region, answers: answers);
    });
    if (done == null || !mounted) return null;
    final (fill, whole) = prepared!;
    final applied = done.report?.applied;
    final fields = _fields.sublist(whole.left, whole.right + 1);
    final wide = fields.where((field) => _fills(field.kind)).length;
    final cells = (fill.onto.length + fill.added) * wide;
    _state.inform(
      'Filled ${counted(cells, 'cell')}',
      undo: _state.undoFor(applied),
    );
    await _selectWritten(whole, seen ?? _range.range);
    return (wrote: applied != null, continues: done.continues);
  }

  static bool _fills(FieldKind kind) => switch (kind) {
    .createdBy ||
    .createdTime ||
    .editedBy ||
    .editedTime ||
    .formula ||
    .id ||
    .button ||
    .agent => false,
    _ => true,
  };

  Future<void> _fillOtherwise(bool repeat) async {
    final offer = _fillOffer;
    final whole = _range.range;
    if (offer == null || whole == null || offer.fill.repeat == repeat) return;
    if (_state.revising) return;
    final BridgeCellFill(:from, :onto, :added, :up, :values) = offer.fill;
    final fill = BridgeCellFill(
      from: from,
      onto: onto,
      added: added,
      up: up,
      repeat: repeat,
      values: values,
    );
    try {
      final filled = await _writeFill(null, () async {
        if (offer.edits != _editsSeen) return null;
        if (offer.wrote) await _state.undoInTurn();
        return (fill, whole);
      });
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
      _picked(CellRange(from, left, from, right)),
      math.max(1, height - 1),
      repeat: true,
    );
  }

  void _fillToEnd() {
    final range = _range.range;
    final last = (_rows.count ?? 0) - 1;
    if (range == null || range.bottom >= last) return;
    unawaited(_fillRows(_picked(range), last - range.bottom));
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
    final picked = _picked(range);
    _fillSource = (picked: picked, ids: _rowsOf(picked)..ignore());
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
