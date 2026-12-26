part of 'table_block.dart';

const _marginWidth = 24.0;

class const _PageClip(final Rect page) extends CustomClipper<Rect> {
  @override
  Rect getClip(Size size) => page;

  @override
  bool shouldReclip(_PageClip old) => old.page != page;
}

extension _TableBlockPicks on _TableBlockState {
  bool get _showsTable => widget.fullPage || _tab.layout == .table;

  bool get _mayPick => !_overTables && _showsTable;

  bool get _tapTicks => touchFirst && _picks.active;

  PickedRow _pickedAs(BridgeRow row) =>
      (table: row.table ?? _block, row: row.id);

  bool _isPicked(BridgeRow? row) =>
      row != null && _picks.active && _picks.holds(_pickedAs(row));

  Future<List<PickedRow>> _listedRows([int start = 0, int? count]) async => [
    for (final id in await _rows.ids(start, count ?? _rows.count ?? 0))
      (table: id.table ?? _block, row: id.row),
  ];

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
    _showMargin();
    _update(() {});
  }

  void _showMargin() {
    final show =
        _mayPick && (_picks.active || _headerHovered || _marginHovered);
    if (show != _margin.isShowing) show ? _margin.show() : _margin.hide();
  }

  void _hoverHeader(bool hovered) {
    _update(() => _headerHovered = hovered);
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
      _picks.toggle(_pickedAs(row), line);
    }
  }

  Future<int?> _lineOf(Object? line) async => line is! String
      ? null
      : _indexOf(line) ??
            await _rows.find((row) => rowKey(row) == line.split('#').first);

  Future<void> _pickTo(int index) async {
    final turn = _picks.begin();
    _reaching = index;
    try {
      final from = await _lineOf(_picks.anchor) ?? index;
      final top = math.min(from, index);
      final rows = await _listedRows(top, (from - index).abs() + 1);
      await _rows.load(index);
      final line = _rows.keyAt(index);
      if (line == null || !_picks.goesOn(turn)) return;
      _picks
        ..anchor ??= line
        ..extend(rows, line);
    } on Object catch (error) {
      _report(error);
    } finally {
      if (_picks.goesOn(turn)) _reaching = null;
    }
  }

  Future<void> _reach(int by, {required bool far}) async {
    final last = (_rows.count ?? 0) - 1;
    if (last < 0) return;
    final anchor = _picks.anchor;
    final at =
        _reaching ??
        await _lineOf(_picks.reach) ??
        _cells.selected?.$1 ??
        (by > 0 ? -1 : last + 1);
    if (!_picks.active || anchor != null && _picks.anchor != anchor) return;
    final to = far ? (by > 0 ? last : 0) : (at + by).clamp(0, last);
    _reveal(to, 0);
    await _pickTo(to);
  }

  void _pickRange() {
    final range = _range.range;
    final first = range == null ? null : _rows.at(range.top);
    final line = range == null ? null : _rows.keyAt(range.top);
    if (range == null || first == null || line == null) return;
    if (range.height == 1 || !_picks.holds(_pickedAs(first))) {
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
    final (shift, meta) = (keys.isShiftPressed, keys.isMetaPressed);
    if (keys.isAltPressed || keys.isControlPressed) {
      return _picks.active ? keyWhilePicked(event, inCells: true) : null;
    }
    final repeated = event is KeyRepeatEvent;
    if (event.logicalKey == .space && shift && !meta) {
      if (_cells.selected == null) return null;
      if (!repeated) _pickRange();
      return .handled;
    }
    if (!_picks.active) return null;
    switch (event.logicalKey) {
      case .escape when !shift && !meta:
        _picks.clear();
      case .arrowUp when shift:
        unawaited(_reach(-1, far: meta));
      case .arrowDown when shift:
        unawaited(_reach(1, far: meta));
      case .keyA when meta && !shift:
        if (!repeated) _pickAll();
      default:
        if (!deletesPicked(context, event)) {
          return keyWhilePicked(event, inCells: true);
        }
        if (!repeated) unawaited(_deletePicked());
    }
    return .handled;
  }

  Widget _picksBar(TableData data) => RowPicksBar(
    data: data,
    picks: _picks,
    revision: _revision + _rows.reads,
    owner: context,
  );

  Widget? _tickTarget(int index) => !_tapTicks
      ? null
      : Positioned.fill(
          child: GestureDetector(behavior: .opaque, onTap: () => _tick(index)),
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
      final offset = _down.hasClients ? _down.offset : 0.0;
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
