part of 'table_block.dart';

typedef _Picked = ({
  CellRange range,
  List<String> fields,
  RowPicture picture,
  int version,
});

typedef _Send = Future<BridgePastedCells> Function(
  LiquidWorkspace workspace,
  BridgeAnswers? answers,
);

String pastedText(BridgePasteReport report) {
  final BridgePasteReport(:rows, :changed, :added, :fields, :options) = report;
  String named(String one, List<String> names) => [
    names.length == 1 ? one : '${one}s',
    names.take(3).map((name) => '“$name”').join(', '),
    if (names.length > 3) 'and ${grouped(names.length - 3)} more',
  ].join(' ');
  final made = [
    if (fields.isNotEmpty) named('field', fields),
    if (options.isNotEmpty) named('option', options),
    for (final linked in report.linked)
      '${counted(linked.rows, 'row')} in ${titled(linked.table)}',
  ];
  final done = [
    if (changed > 0) '${grouped(changed)} changed',
    if (added > 0) '${grouped(added)} added',
  ];
  return [
    'Pasted ${counted(rows, 'row')}'
        '${done.isEmpty ? '' : ': ${done.join(', ')}'}.',
    if (made.isNotEmpty) 'New: ${made.join(', ')}.',
    if (report.namesSkipped) 'The first line held the field names.',
    if (report.columnsLeft > 0)
      '${counted(report.columnsLeft, 'column')} had no field to go to.',
    if (report.rowsLeft > 0)
      '${counted(report.rowsLeft, 'row')} had no row to go to.',
  ].join(' ');
}

extension _TableBlockRange on _TableBlockState {
  BridgeRegion get _region => regionOf(_cells.numbers, _cells.days);

  BridgeCellRange _rangeOver(
    List<BridgeRowId> rows,
    List<BridgeField> fields, [
    List<BridgeQuery> queries = const [],
    int version = 0,
    bool copying = false,
  ]) {
    final joined = _joinedNow;
    final tables = [
      if (joined == null)
        BridgeRangeTable(
          table: _block,
          fields: [for (final field in fields) field.id],
        )
      else
        for (final table in joined.joined.tables)
          BridgeRangeTable(
            table: table.id,
            fields: [
              for (final field in fields)
                copying && field.id == tableColumn
                    ? tableColumn
                    : joined.nativeOf(table.id, field.id)?.id,
            ],
          ),
    ];
    final at = {
      for (final (index, table) in tables.indexed) table.table: index,
    };
    return BridgeCellRange(
      version: version,
      queries: queries,
      tables: tables,
      rows: [
        for (final id in rows)
          BridgeRangeRow(
            table: id.table == null ? 0 : at[id.table] ?? (throw changedRows()),
            row: id.row,
          ),
      ],
    );
  }

  (int, int) get _queryRevision => (_reads, _rows.generation);

  _Picked _picked(CellRange range) => (
    range: range,
    fields: [
      for (final field in _fields.sublist(range.left, range.right + 1))
        field.id,
    ],
    picture: _rows.picture(_lastRead),
    version: _state.pendingValues.version(_rows.at(range.top)),
  );

  List<BridgeField> _fieldsOf(_Picked picked) => [
    for (final id in picked.fields)
      _fields.byId(id) ??
          (throw 'a field is gone meanwhile. Select the cells again.'),
  ];

  Future<BridgeCellRange> _cellsIn(
    _Picked picked, {
    bool remember = false,
    bool copying = false,
  }) async {
    final CellRange(:top, :height) = picked.range;
    final (:ids, :queries) = await picked.picture.span(top, height);
    if (!mounted || ids.length != height) throw changedRows();
    if (remember) _rows.remember(picked.picture, top, ids);
    return _rangeOver(ids, _fieldsOf(picked), queries, picked.version, copying);
  }

  Future<void> _work(
    String what,
    String doing,
    Future<void> Function(_Picked picked, WriteInTurn write) run,
  ) async {
    final range = _range.range;
    if (range == null) return;
    final picked = _picked(range);
    try {
      await _state.inTurn(doing, (write) => run(picked, write));
    } on Object catch (error) {
      _state.report('Liquid did not $what: $error');
    }
  }

  Future<void> _copyCells({bool names = false, bool cut = false}) => _work(
    cut ? 'cut the cells' : 'copy the cells',
    cut ? 'Cutting…' : 'Copying…',
    (picked, write) async {
      final fields = _fieldsOf(picked);
      final cells = await _cellsIn(picked, copying: true);
      final copied = await _state.workspace.copyCells(
        range: cells,
        names: names ? [for (final field in fields) field.name] : null,
        region: _region,
      );
      await writeCells(copied);
      if (cut) {
        await write(
          (workspace) =>
              workspace.cutCells(range: cells, region: _region, copied: copied),
          (applied) => applied,
        );
      }
    },
  );

  Future<void> _clearCells() =>
      _work('clear the cells', 'Clearing…', (picked, write) async {
        final cells = await _cellsIn(picked);
        await write(
          (workspace) => workspace.clearCells(range: cells),
          (applied) => applied,
        );
      });

  Future<void> _removeRows() async {
    final range = _range.range;
    if (range == null) return;
    final picked = _picked(range);
    await removeRows(
      context,
      _state,
      count: range.height,
      asks: false,
      reads: _rows.mayHavePages(range.top, range.bottom),
      note: 'Their Pages go with them.',
      range: () => _cellsIn(picked),
    );
  }

  List<BridgeFieldCell> _newRowCells() => _table.rowCells({
    for (final entry in _state.newRowValues(_liveFilters).entries)
      entry.key: entry.value.first,
  }, _liveFilters);

  Future<void> _paste({bool plain = false}) async {
    final range = _cells.onNew
        ? CellRange.between(_cells.selected!, _cells.selected!)
        : _range.range;
    if (range == null) return;
    final CellRange(:top, :left, :height, :width) = range;
    final picked = _picked(range);
    final into = _cells.target;
    final following = _cells.following;
    final state = _state;
    final tab = _tab.id;
    final fill = _newRowCells();
    final edit = _cells.editing
        ? (_cells.editVersion, _cells.edit.value)
        : null;
    Pasted? files;
    try {
      final done = await _answered('Paste', () async {
        final read = await readClipboard();
        if (read.skippedNotice case final told?) state.report(told);
        if (!mounted ||
            tab != _tab.id ||
            edit != null &&
                (edit != (_cells.editVersion, _cells.edit.value) ||
                    !_cells.editing && into == null)) {
          state.report(
            'Paste again: the first paste was still being inserted.',
          );
          return null;
        }
        if (edit != null &&
            _cells.editing &&
            !_cells.pasteIntoEmpty(read, plain: plain)) {
          return null;
        }
        final file = into?.$2.kind == .file;
        if (file && (read.files.isNotEmpty || read.image != null)) {
          files = read;
          return null;
        }
        final clipboard = cellsOf(read, plain: plain);
        if ([clipboard.text, clipboard.html, clipboard.own].nonNulls.isEmpty) {
          return null;
        }
        final first = _fieldsOf(picked).first;
        final fields = _fields.sublist(_fields.indexOf(first));
        final size = await pasteHeight(
          clipboard: clipboard,
          plain: plain,
          fields: [for (final field in fields) field.name],
          height: height,
          width: width,
        );
        final BridgeCellRange cells;
        if (following == null) {
          final (:ids, :queries) = await picked.picture.span(top, size);
          cells = _rangeOver(ids, fields, queries, picked.version);
        } else {
          final row = await following;
          if (row == null || size > 1) throw changedRows();
          cells = _rangeOver(
            [BridgeRowId(row: row)],
            fields,
            const [],
            picked.version,
          );
        }
        final target = BridgePasteTarget(
          range: cells,
          height: height,
          width: width,
          grows: !_overTables,
          fill: fill,
        );
        return (LiquidWorkspace workspace, BridgeAnswers? answers) =>
            workspace.pasteCells(
              plain: plain,
              clipboard: clipboard,
              target: target,
              region: _region,
              answers: answers,
            );
      });
      if ((into, files) case (final into?, final files?)) {
        return await _cells.pasteFiles(into, files);
      }
      if (done?.report case final report?) {
        final BridgePasteReport(:rows, :columns, :fields, :options) = report;
        if (rows * columns > 1 || fields.isNotEmpty || options.isNotEmpty) {
          _state.inform(
            pastedText(report),
            undo: _state.undoFor(report.applied),
          );
        }
        await _selectWritten(
          CellRange(top, left, top + rows - 1, left + columns - 1),
          range,
        );
      }
    } on Object catch (error) {
      _state.report('Liquid did not paste the cells: $error');
    }
  }

  Future<BridgePastedCells?> _answered(
    String action,
    Future<_Send?> Function() prepare,
  ) async {
    final doing = action == 'Paste' ? 'Pasting…' : 'Filling…';
    _Send? send;
    BridgeAnswers? answers;
    while (true) {
      final done = await _state.inTurn(doing, (write) async {
        final sent = send ??= await prepare();
        if (sent == null) return null;
        return write(
          (workspace) => sent(workspace, answers),
          (done) => done.report?.applied,
        );
      }, cancel: _state.workspace.stopChange);
      final asked = done?.asked;
      if (asked == null) return done;
      if (!mounted) return null;
      final question = asked.questions.first;
      if (asked.rows == 1 && asked.columns == 1 && question.table == null) {
        _cells.refuse('${misfitText(question, 1)}.');
        return null;
      }
      final given = await askMisfits(
        context,
        asked,
        action: action,
        again: answers != null,
      );
      if (given == null) return null;
      answers = BridgeAnswers(asked: asked.asked, answers: given);
    }
  }

  Future<void> _selectWritten(CellRange written, CellRange? seen) async {
    await _readToEnd();
    final moves =
        _liveSorts.isNotEmpty ||
        _liveFilters.isNotEmpty ||
        _search.isNotEmpty ||
        _grouping != null;
    if (!mounted || moves || _cells.editing || _cells.picking) return;
    if (seen == _range.range) _range.select(written);
  }

  KeyEventResult? _rangeKey(KeyEvent event) {
    if (_addingField != null) return _newNameKey(_cells.cellsFocus, event);
    if (_pickKey(event) case final done?) return done;
    if (_tab.layout != .list &&
        !widget.fullPage &&
        !_range.several &&
        !_picks.active) {
      final row = _cells.selected?.$1;
      final by = switch (event.logicalKey) {
        .arrowUp when row == 0 || row == null && event is KeyRepeatEvent => -1,
        .arrowDown
            when row == (_rows.count ?? 0) - (_cells.hasNew() ? 0 : 1) ||
                row == null && event is KeyRepeatEvent =>
          1,
        _ => 0,
      };
      if (by != 0 &&
          Keys(event.logicalKey).repeating.accepts(event, .instance)) {
        final index = widget.views.indexOf(widget.view.id);
        if (index != null && widget.views.adjacent(index, by)) return .handled;
      }
    }
    if (_tab.layout == .list) return _listKey(event);
    if (_cells.selected == null) return null;
    if (_cells.onNew && !isPaste(event) && !isPlainPaste(event)) return null;
    final keys = HardwareKeyboard.instance;
    final alone = !keys.isOtherLeadPressed && !keys.isAltPressed;
    final meta = alone && keys.isLeadPressed && !keys.isShiftPressed;
    Future<void> Function()? run;
    switch (event.logicalKey) {
      case .f10 when alone && !keys.isLeadPressed && keys.isShiftPressed:
      case .contextMenu:
        final (row, field) = _cells.selected!;
        final box = _rowsKey.currentContext?.findRenderObject();
        if (box is! RenderBox || field >= _starts.length) return null;
        final line = _rows.lines?.lineOf(row) ?? row;
        final at = box.localToGlobal(
          Offset(
            field == 0 ? _along : _starts[field],
            (line + 1) * WsMetrics.rowTable - _down.offset,
          ),
        );
        run = () => _rangeMenu(row, field, at);
      case .keyC when meta:
        run = _copyCells;
      case .keyX when meta:
        run = () => _copyCells(cut: true);
      case .keyV when isPaste(event):
        run = _paste;
      case .keyV when isPlainPaste(event):
        run = () => _paste(plain: true);
      case .backspace || .delete
          when _range.several && alone && !keys.isLeadPressed:
        run = _clearCells;
      default:
        final keymap = Keymap.of(context);
        if (keymap.pressed(event, .fillDown)) {
          run = _fillDown;
        } else if (_range.several && keymap.pressed(event, .deleteRow)) {
          run = _removeRows;
        }
    }
    if (run == null) return _range.key(event) == .handled ? .handled : null;
    if (event is! KeyRepeatEvent) unawaited(run());
    return .handled;
  }

  (BridgeField, String?) _addressIn(CellRange range) {
    final column = _fields[range.left];
    final row = range.height * range.width == 1 ? _rows.at(range.top) : null;
    if (row == null) return (column, null);
    final field = _dataNow.fieldIn(row, column) ?? column;
    return (field, addressOf(field.address, cellOf(row, field.id)?.text));
  }

  List<MenuEntry> _rangeRows(
    ValueChanged<VoidCallback> choose, {
    bool short = false,
  }) {
    final range = _range.range;
    if (range == null) return const [];
    MenuRow row(
      IconData icon,
      String label,
      Future<void> Function() run, {
      String? keys,
      bool danger = false,
    }) => MenuRow(
      icon: icon,
      label: label,
      detail: touchFirst ? null : keys,
      danger: danger,
      onTap: () => choose(() => unawaited(run())),
    );
    final (field, address) = _addressIn(range);
    return [
      if (!short && _mayPick) ...[
        row(
          LucideIcons.squareCheck,
          range.height == 1 ? 'Select row' : 'Select ${range.height} rows',
          () async => _pickRange(),
          keys: shownKeys('⇧Space'),
        ),
        const MenuDivider(),
      ],
      if (address != null)
        row(
          field.shown.icon,
          opensAddress(field.address!),
          () => openAddress(address),
        ),
      if (!short)
        row(LucideIcons.copy, 'Copy', _copyCells, keys: shownKeys('⌘C')),
      row(
        LucideIcons.clipboardCopy,
        'Copy with field names',
        () => _copyCells(names: true),
      ),
      if (!short) ...[
        row(LucideIcons.clipboardPaste, 'Paste', _paste, keys: shownKeys('⌘V')),
        row(
          LucideIcons.arrowDownToLine,
          'Fill down',
          _fillDown,
          keys: Keymap.of(context).label(.fillDown),
        ),
        const MenuDivider(),
        row(LucideIcons.eraser, 'Clear', _clearCells, keys: shownKeys('⌫')),
      ],
      row(
        LucideIcons.trash,
        'Delete ${counted(range.height, 'row')}',
        _removeRows,
        danger: true,
      ),
    ];
  }

  void _selectRow(String row) {
    if (_indexOf(row) case final index?) {
      _range.rowsTo(index);
      _cells.cellsFocus.requestFocus();
    }
  }

  void _selectColumn(String field) {
    final at = _fields.indexWhere((shown) => shown.id == field);
    if (at < 0) return;
    _range.column(at);
    _cells.cellsFocus.requestFocus();
  }

  void _cellTapped(int row, int field) {
    _held = _filling = false;
    _picks.clear();
    if (HardwareKeyboard.instance.isShiftPressed &&
        _cells.selected != null &&
        !_cells.editing) {
      _range.to(row, field);
      return _cells.cellsFocus.requestFocus();
    }
    _cells.tap(row, field);
  }

  void _cellHeld(int row, int field) {
    if (_tapTicks) return;
    _cells.select(row, field);
    if (_cells.editing) return;
    _cells.cellsFocus.requestFocus();
    _update(() => _held = true);
  }

  Future<void> _rangeMenu(int row, int field, Offset at) async {
    if (_picks.count > 1 && _isPicked(_rows.at(row))) {
      await _tools.currentState?.menuAt(at);
      return;
    }
    if (!(_range.range?.holds(row, field) ?? false)) _cells.select(row, field);
    if (_cells.editing) return;
    _cells.cellsFocus.requestFocus();
    final chosen = await showContextMenu<VoidCallback>(context, at, _rangeRows);
    chosen?.call();
  }

  void _rangeChanged() {
    if (_fillOffer != null) _fillOffer = null;
    unawaited(_summary());
    _announceLater();
    if (mounted) _point(() {});
  }

  Future<void> _summarize() async {
    final range = _range.several ? _range.range : null;
    if (range == null) {
      if (_summed) _state.showSelected(null);
      _summed = false;
      return;
    }
    _summed = true;
    final reads = _rowReads;
    var text = counted(range.height * range.width, 'cell');
    try {
      final cells = await _cellsIn(_picked(range), remember: true);
      final found = await _state.workspace.rangeSummary(range: cells);
      String shown(double number) =>
          fieldNumberText(found.format, _cells.numbers, number, computed: true);
      text = [
        counted(found.cells, 'cell'),
        if (found.sum case final sum?) 'Sum ${shown(sum)}',
        if (found.average case final average?) 'Average ${shown(average)}',
      ].join(' · ');
    } on Object catch (_) {}
    if (mounted && _summed && reads == _rowReads && range == _range.range) {
      _state.showSelected(text);
    }
  }

  void _announceLater({bool changed = false}) {
    _announcing?.cancel();
    if (!SemanticsBinding.instance.semanticsEnabled) return;
    _announcing = Timer(Duration(milliseconds: _range.several ? 600 : 150), () {
      final text = _cells.entered
          ? titled(_database?.name ?? widget.view.title)
          : _rangeName();
      if (!mounted || text == null) return;
      if (changed &&
          (!_cells.cellsFocus.hasPrimaryFocus || text == _lastAnnouncement)) {
        return;
      }
      _lastAnnouncement = text;
      announce(context, text);
    });
  }

  String? _rangeName() {
    if (_cells.selected case (_, final field) when _cells.onNew) {
      return 'New, ${_fields[field].name}';
    }
    final range = _range.range;
    if (range == null) return null;
    String both(String first, String last) =>
        first == last ? first : '$first to $last';
    String named(int row) => switch (_rows.at(row)) {
      final shown? =>
        shownIdOf(shown) ?? rowTitle(shown, _dataNow.of(shown).database),
      null => 'row ${row + 1}',
    };
    if ((_tab.layout, _cells.target) case (
      BridgeLayout.list,
      (final row, final field, final value),
    )) {
      final data = _dataNow;
      return [
        field.name,
        if (field.kind == .checkbox)
          (value?.checked ?? false) ? 'checked' : 'unchecked',
        _listLabel(data, range.top, rowTitle(row, data.of(row).database)),
      ].join(', ');
    }
    return [
      if (!range.single)
        counted(range.height * range.width, 'cell')
      else if (_cells.target case (
        _,
        BridgeField(kind: .checkbox),
        final value,
      ))
        (value?.checked ?? false) ? 'checked' : 'unchecked'
      else if (_cells.target case (_, final field, final cell?)
          when cell.kind != .empty)
        _heldText(field, cell)
      else
        'Empty',
      both(titled(_fields[range.left].name), titled(_fields[range.right].name)),
      both(named(range.top), named(range.bottom)),
    ].join(', ');
  }

  int _rowNear(int line) {
    final lines = _rows.lines;
    if (lines == null) return line;
    final at = line.clamp(0, lines.lineCount - 1);
    for (var above = at; above >= 0; above--) {
      if (lines.at(above).row case final row?) return row;
    }
    return 0;
  }

  int _lineAt(double y) =>
      ((y + (_down.hasClients ? _down.offset : 0)) / WsMetrics.rowTable)
          .floor();

  Offset? _inRows(Offset global) =>
      switch (_rowsKey.currentContext?.findRenderObject()) {
        final RenderBox box when box.hasSize => box.globalToLocal(global),
        _ => null,
      };

  int _fieldNear(double x) {
    final offset = _along;
    if (x - offset < _first) return 0;
    return _starts
        .lastIndexWhere((start) => start <= x)
        .clamp(0, _fields.length - 1);
  }

  CellPlace? _cellNear(Offset global) {
    final local = _inRows(global);
    final count = _rows.count ?? 0;
    if (local == null || count == 0 || _fields.isEmpty) return null;
    return (
      _rowNear(_lineAt(local.dy)).clamp(0, count - 1),
      _fieldNear(local.dx),
    );
  }

  CellPlace? _cellAt(Offset global) {
    final local = _inRows(global);
    if (local == null || local.dy < 0 || local.dx > _starts[_fields.length]) {
      return null;
    }
    final line = _lineAt(local.dy);
    final lines = _rows.lines;
    final row = lines == null ? line : lines.at(line).row;
    if (row == null || row >= (_rows.count ?? 0)) return null;
    return (row, _fieldNear(local.dx));
  }

  bool _maySelect(Offset at) {
    final place = _cellAt(at);
    return place != null &&
        !((_cells.editing || _cells.picking) && _cells.selected == place);
  }

  void _selectFrom(Offset at) {
    final place = _cellAt(at);
    if (place == null || _tapTicks) return;
    final (row, field) = place;
    _picks.clear();
    if (HardwareKeyboard.instance.isShiftPressed && _cells.selected != null) {
      _range.to(row, field, reveal: false);
    } else {
      _cells.select(row, field);
    }
    if (_cells.editing) return;
    _cells.cellsFocus.requestFocus();
    _dragged = _selectTo;
  }

  void _selectTo(Offset at) {
    if (_cellNear(at) case (final row, final field)) {
      _range.to(row, field, reveal: false);
    }
  }

  void _dragMoved(Offset at) {
    if (_dragged == null) return;
    _dragAt = at;
    _dragged!(at);
    final target = Rect.fromCenter(center: at, width: 32, height: 32);
    for (final scroller in _scrollers ??= _edgeScrollers()) {
      scroller.startAutoScrollIfNecessary(target);
    }
  }

  List<EdgeDraggingAutoScroller> _edgeScrollers() => [
    for (final scroll in [_down, _sideways])
      if (scroll.hasClients)
        if (scroll.position.context case final ScrollableState scrollable)
          EdgeDraggingAutoScroller(
            scrollable,
            velocityScalar: 50,
            onScrollViewScrolled: () {
              if (_dragAt case final at?) _dragMoved(at);
            },
          ),
  ];

  void _dragEnded() {
    for (final scroller in _scrollers ?? const <EdgeDraggingAutoScroller>[]) {
      scroller.stopAutoScroll();
    }
    _scrollers = null;
    _dragged = null;
    _dragAt = null;
  }

  DragPart get _rangeDrag => (
    start: _selectFrom,
    move: _dragMoved,
    end: _dragEnded,
    cancel: _dragEnded,
  );

  DragPart get _cornerDrag => (
    start: (_) => _dragged = _selectTo,
    move: _dragMoved,
    end: _dragEnded,
    cancel: _dragEnded,
  );

  Widget _withHandle(int row, int field, Widget cell) {
    final range = _range.range;
    if (range == null ||
        _cells.editing ||
        _cells.picking ||
        (row, field) != (range.bottom, range.right)) {
      return cell;
    }
    final round = _held && !_filling;
    final around = RangeHandle.around;
    return Stack(
      children: [
        cell,
        Positioned(
          right: -around,
          bottom: -around,
          child: RangeHandle(
            key: const Key('fill handle'),
            onDown: _grip.addPointer,
            onDoubleTap: round ? null : _fillToEnd,
            round: round,
          ),
        ),
      ],
    );
  }

  Widget _belowCells() {
    final offer = _fillOffer;
    final child = _held && _range.range != null && !_cells.editing
        ? _touchBar()
        : offer == null || offer.edits != _editsSeen
        ? null
        : Segments(
            options: const [(false, 'Continue'), (true, 'Repeat')],
            selected: offer.fill.repeat,
            onSelect: (repeat) => unawaited(_fillOtherwise(repeat)),
            dense: true,
          );
    if (child == null) return const SizedBox.shrink();
    return Padding(
      padding: const .only(top: WsMetrics.space2),
      child: Align(alignment: .centerLeft, child: child),
    );
  }

  Widget _touchBar() => Column(
    crossAxisAlignment: .start,
    spacing: WsMetrics.space1,
    children: [
      ValueListenableBuilder(
        valueListenable: _state.selectedCells,
        builder: (context, text, _) => Text(
          text ?? counted(1, 'cell'),
          style: smallStyle(context.ws.textMuted),
        ),
      ),
      SingleChildScrollView(
        scrollDirection: .horizontal,
        child: Row(
          children: [
            if (_mayPick) GhostButton(label: 'Select', onPressed: _pickRange),
            GhostButton(
              label: 'Copy',
              onPressed: () => unawaited(_copyCells()),
            ),
            GhostButton(label: 'Paste', onPressed: () => unawaited(_paste())),
            GhostButton(
              label: 'Fill',
              on: _filling,
              onPressed: () => _update(() => _filling = !_filling),
            ),
            GhostButton(
              label: 'Clear',
              onPressed: () => unawaited(_clearCells()),
            ),
            MenuButton<VoidCallback>(
              onSelected: (run) => run(),
              entries: (choose) => _rangeRows(choose, short: true),
              trigger: (open) =>
                  GhostButton(label: 'More', onPressed: open ?? () {}),
            ),
          ],
        ),
      ),
    ],
  );
}
