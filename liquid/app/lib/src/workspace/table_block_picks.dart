part of 'table_block.dart';

const _marginWidth = 24.0;

class const _PageClip(final Rect page) extends CustomClipper<Rect> {
  @override
  Rect getClip(Size size) => page;

  @override
  bool shouldReclip(_PageClip old) => old.page != page;
}

extension _TableBlockPicks on _TableBlockState {
  bool get _showsTable => _tab.layout == .table || _tab.layout == .list;

  bool get _mayPick => !_overTables && _showsTable;

  bool get _tapTicks => touchFirst && _picks.active;

  PickedRow _pickedAs(BridgeRow row) =>
      (table: row.table ?? _block, row: row.id);

  bool _isPicked(BridgeRow? row) =>
      row != null && _picks.active && _picks.holds(_pickedAs(row));

  Future<List<PickedRow>> _listedRows() async {
    final block = _block;
    return [
      for (final id in await _rows.ids(0, _rows.count ?? 0))
        (table: id.table ?? block, row: id.row),
    ];
  }

  BridgeRowsShown _rowsShown() {
    final (setup, lines) = (_rowsSetup, _rows.lines);
    return BridgeRowsShown(
      query: query(
        .rows,
        block: _block,
        page: _table.onPage,
        sorts: setup.sorts,
        filters: setup.filters,
        search: setup.search,
      ),
      groups: groupsShown(
        setup.tab,
        group: setup.grouped,
        groups: lines?.groups ?? const [],
        split: setup.split,
        subs: [
          for (final sub in lines?.subs ?? const <BridgeSubGroup>[]) sub.group,
        ],
      ),
    );
  }

  void _picksChanged() {
    if (!mounted) return;
    if (_selectingTurn case final turn? when !_picks.goesOn(turn)) {
      _stopSelecting();
    }
    _showMargin();
    _update(() {});
  }

  void _showMargin() {
    final show =
        _tab.layout == .table &&
        _mayPick &&
        (_picks.active || _headerHovered || _marginHovered);
    if (show != _margin.isShowing) show ? _margin.show() : _margin.hide();
  }

  void _hoverHeader(bool hovered) {
    _point(() => _headerHovered = hovered);
    _showMargin();
  }

  void _tick(int index) {
    final row = _rows.at(index);
    final line = _rows.keyAt(index);
    if (row == null || line == null) return;
    _cells.cellsFocus.requestFocus();
    if (HardwareKeyboard.instance.isShiftPressed && _picks.anchor != null) {
      unawaited(_pickTo(index));
    } else {
      _rows.rememberAnchor();
      _picks.toggle(_pickedAs(row), line);
    }
  }

  Future<int?> _lineOf(Object? line) async => line is! String
      ? null
      : _indexOf(line) ??
            await _rows.find((row) => rowKey(row) == line.split('#').first);

  void _stopSelecting() {
    _reaching = null;
    _selectingTurn = null;
    if (_selecting == null) return;
    _selecting!.cancel();
    _selecting = null;
    final state = _state;
    scheduleMicrotask(() {
      if (state.selectedCells.value == 'Selecting…') state.showSelected(null);
    });
  }

  Future<void> _reach(int by, {required bool far}) =>
      _pickTo(null, by: by, far: far);

  Future<void> _pickTo(int? index, {int by = 0, bool far = false}) async {
    final last = (_rows.count ?? 0) - 1;
    if (last < 0) return;
    final picture = _rows.picture(_lastRead);
    final turn = _selectingTurn = _picks.begin();
    _selecting ??= Timer(const Duration(milliseconds: 500), () {
      if (mounted && _picks.active) _state.showSelected('Selecting…');
    });
    try {
      final anchor = _picks.anchor;
      if (index == null) {
        final start = _reaching ?? _lineOf(_picks.reach);
        final fallback = _cells.selected?.$1 ?? (by > 0 ? -1 : last + 1);
        _reaching = start.then(
          (at) => far
              ? (by > 0 ? last : 0)
              : ((at ?? fallback) + by).clamp(0, last),
        );
        index = await _reaching!;
        if (!mounted || !_picks.goesOn(turn)) return;
        _reveal(index, 0);
      } else {
        _reaching = Future.value(index);
      }
      final from =
          await _lineOf(anchor) ??
          (anchor == null ? index : throw changedRows());
      if (!mounted || !_picks.goesOn(turn)) return;
      final top = math.min(from, index);
      final size = (from - index).abs() + 1;
      final (:ids, queries: _) = await picture.span(top, size);
      if (ids.length != size ||
          anchor is String && ids[from - top].row != anchor.split('#').first) {
        throw changedRows();
      }
      final rows = [
        for (final id in ids) (table: id.table ?? _block, row: id.row),
      ];
      final line = picture.lineKey(index, ids[index - top].row);
      if (!mounted || !_picks.goesOn(turn)) return;
      _picks
        ..anchor ??= line
        ..extend(rows, line);
    } on Object catch (error) {
      if (mounted && _picks.goesOn(turn)) {
        _state.report('Liquid did not extend the selection: $error');
      }
    } finally {
      if (_picks.goesOn(turn)) _stopSelecting();
    }
  }

  void _pickRange() {
    final range = _range.range;
    final first = range == null ? null : _rows.at(range.top);
    final line = range == null ? null : _rows.keyAt(range.top);
    if (range == null || first == null || line == null) return;
    if (range.height == 1 || !_picks.holds(_pickedAs(first))) {
      _rows.rememberAnchor();
      _picks.toggle(_pickedAs(first), line);
    }
    if (range.height > 1) {
      _picks.anchor = line;
      unawaited(_pickTo(range.bottom));
    }
    if (touchFirst) _cells.clear();
    _held = _filling = false;
    _range.drop();
  }

  Future<void> _deletePicked() => deletePicked(context, _state, _block, _picks);

  void _pickAll() =>
      unawaited(_picks.all().then<void>((_) {}, onError: _report));

  KeyEventResult? _pickKey(KeyEvent event) {
    if (!_mayPick || _cells.editing || _cells.picking) return null;
    final keys = HardwareKeyboard.instance;
    if (event.logicalKey == .space &&
        keys.isShiftPressed &&
        !keys.isAltPressed &&
        !keys.isControlPressed &&
        !keys.isMetaPressed) {
      if (_cells.selected == null) return null;
      if (event is! KeyRepeatEvent) _pickRange();
      return .handled;
    }
    if (!_picks.active) return null;
    return keyWhilePicked(
      context,
      event,
      _picks,
      inCells: true,
      reach: (by, {required far}) => unawaited(_reach(by, far: far)),
      onError: _report,
      delete: () => unawaited(_deletePicked()),
    );
  }

  Widget _picksBar(TableData data) => RowPicksBar(
    key: _tools,
    data: data,
    picks: _picks,
    revision: _showsTable ? _rows.reads : _revision,
    owner: context,
  );

  Widget? _tickTarget(int index) => !_tapTicks
      ? null
      : Positioned.fill(
          child: GestureDetector(
            behavior: .opaque,
            excludeFromSemantics: true,
            onTap: () => _tick(index),
          ),
        );

  Widget _pickBox(int index, BridgeRow row) => PickBox(
    key: ValueKey('pick ${rowKey(row)}'),
    ticked: _isPicked(row),
    label: 'Select ${rowTitle(row, _dataNow.of(row).database)}',
    onTap: () => _tick(index),
  );

  Widget? _handleBox(String line) {
    final index = _mayPick ? _indexOf(line) : null;
    final row = index == null ? null : _rows.at(index);
    return row == null ? null : _pickBox(index!, row);
  }

  Widget _marginRows(double height) => ListenableBuilder(
    listenable: _down,
    builder: (context, _) {
      const row = WsMetrics.rowTable;
      final offset = _down.positions.lastOrNull?.pixels ?? 0.0;
      final lines = _rows.lines;
      final count = lines?.lineCount ?? _rows.count ?? 0;
      final last = math.min(count, ((offset + height) / row).ceil());
      return Stack(
        children: [
          for (var line = math.max(0, offset ~/ row); line < last; line++)
            if (lines == null ? line : lines.at(line).row case final index?)
              if ((_rows.at(index), _rows.keyAt(index))
                  case (final shown?, final key?)
                  when key != _rowHandles.handleRow ||
                      !_rowHandles.handle.isShowing)
                Positioned(
                  top: line * row - offset + (row - 24) / 2,
                  right: WsMetrics.space1,
                  child: _pickBox(index, shown),
                ),
        ],
      );
    },
  );

  Widget _marginView(BuildContext context) {
    final count = _rows.lines?.lineCount ?? _rows.count ?? 0;
    final height = _fixedOrShown(count) * WsMetrics.rowTable;
    return ClipRect(
      clipper: _PageClip(pageRect(this.context, context)),
      child: Align(
        alignment: .topLeft,
        child: CompositedTransformFollower(
          link: _marginAnchor,
          showWhenUnlinked: false,
          followerAnchor: .topRight,
          child: MouseRegion(
            opaque: false,
            onEnter: (_) => _hoverMargin(true),
            onExit: (_) => _hoverMargin(false),
            child: SizedBox(
              width: _marginWidth,
              child: Column(
                mainAxisSize: .min,
                children: [
                  Container(
                    height: _headerHeight,
                    alignment: .centerRight,
                    padding: const .only(right: WsMetrics.space1),
                    child: _rows.count == null || _rows.count == 0
                        ? null
                        : PickBox(
                            key: const Key('pick all'),
                            ticked: !_picks.active
                                ? false
                                : _picks.full
                                ? true
                                : null,
                            label: 'Select all rows',
                            onTap: () {
                              _cells.cellsFocus.requestFocus();
                              _picks.full ? _picks.clear() : _pickAll();
                            },
                          ),
                  ),
                  if (_picks.active)
                    SizedBox(
                      height: height,
                      width: _marginWidth,
                      child: _marginRows(height),
                    ),
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }

  void _hoverMargin(bool hovered) {
    _marginHovered = hovered;
    _showMargin();
  }
}
