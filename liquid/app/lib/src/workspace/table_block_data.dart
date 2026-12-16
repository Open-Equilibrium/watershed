part of 'table_block.dart';

extension _TableBlockData on _TableBlockState {
  RowsSetup get _rowsSetup => (
    tab: _tab,
    sorts: widget.fullPage ? _pageSorts : _tab.sorts,
    filters: widget.fullPage ? const <BridgeFilter>[] : _tab.filters,
    search: _search.isEmpty ? null : _search,
    grouped: _grouping,
  );

  Future<void> _totalsChanged() async {
    try {
      await _rows.reread();
    } on Object catch (error) {
      _report(error);
    }
    if (mounted) _update(() {});
  }

  int _fixedOrShown(int lineCount) =>
      (widget.fullPage ? null : widget.view.tile?.rows) ??
      math.min(lineCount, tableShownRows);

  double? get _fixedHeight =>
      switch (widget.fullPage ? null : widget.view.tile?.rows) {
        final rows? => rows * WsMetrics.rowTable,
        null => null,
      };

  BridgeField? get _grouping => switch (_database) {
    final database?
        when !widget.fullPage && _tab.layout == BridgeLayout.table =>
      _groupOf(database),
    _ => null,
  };

  String _rowCount(NumberFormat format, int count, List<BridgeFilter> filters) {
    final all = _rows.allRows ?? count;
    return filters.isEmpty && _search.isEmpty
        ? '${format.format(count)} ${count == 1 ? 'row' : 'rows'}'
        : '${format.format(count)} of ${format.format(all)} '
              '${all == 1 ? 'row' : 'rows'}';
  }

  void _setQuery(BridgeMutation change) => unawaited(_write(change));

  Future<void> _writeField(BridgeMutation change) =>
      widget.views.write(change, const []).then((_) {
        if (mounted) unawaited(_read());
      }, onError: (Object _) {});

  Future<BridgeApplied> _addFieldWrite(String text, BridgeFieldKind kind) =>
      widget.views.write(
        mutation(
          BridgeMutationKind.addField,
          page: _page,
          block: _block,
          text: text,
          fieldKind: kind,
          last: true,
        ),
        const [],
      );

  Future<void> _setCell(
    BridgeRow row,
    BridgeField field,
    BridgeCell cell,
  ) async {
    final database = _database;
    if (database == null) return;
    await _data(
      database,
      _cells.numbers,
      _cells.days,
    ).typeCell(row.id, field, cell);
  }

  void _report(Object error) {
    if (mounted) _state.readFailed(error);
  }

  Future<void> _readLinks(BridgeDatabase? database) async {
    for (final field in database?.fields ?? const <BridgeField>[]) {
      final target = field.link;
      if (field.kind != BridgeFieldKind.link || target == null) continue;
      final shown = (await _state.read(
        query(BridgeQueryKind.database, block: target),
      )).database;
      if (shown == null) continue;
      _linkedFields[field.id] = linkedSuggestions(shown);
    }
  }

  Future<void> _read() async {
    final read = ++_reads;
    final request = _cells.request;
    try {
      final answer = await _state.read(
        query(BridgeQueryKind.database, block: _block),
      );
      if (!mounted || read != _reads) return;
      if (_fieldAdded case final field?) {
        if (answer.database?.fields.any((shown) => shown.id == field) ??
            false) {
          _fieldAdded = null;
          _toLastField = true;
        } else if (read > _readsAtFieldAdd) {
          _fieldAdded = null;
        }
      }
      _update(() {
        _database = answer.database;
        _read1 = true;
        _revision++;
      });
      _fieldMenus.read();
      unawaited(_readLinks(answer.database));
      _cells.relocate((id) => _rows.indexWhere((row) => row.id == id), request);
    } on Object catch (error) {
      if (read > _readsAtRowAdd) _rowAdded = false;
      if (read > _readsAtFieldAdd) _fieldAdded = null;
      _report(error);
      return;
    }
    await _rows.reread();
    if (mounted && _rowAdded && _rowsWriting == 0 && read > _readsAtRowAdd) {
      _rowAdded = false;
      _update(() => _toLastRow = true);
    }
  }

  Future<void> _write(BridgeMutation change) =>
      widget.views.write(change, const []).then((_) {}, onError: (Object _) {});
}
