part of 'table_block.dart';

extension _TableBlockData on _TableBlockState {
  RowsSetup get _rowsSetup => (
    tab: _tab,
    sorts: _tab.sorts,
    filters: _tab.filters,
    search: _search.isEmpty ? null : _search,
    grouped: _grouping,
    split: _splitting,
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
    final database? when _tab.layout == .table => _groupOf(database),
    _ => null,
  };

  BridgeField? get _splitting => switch (_database) {
    final database? when _grouping != null => _subGroupOf(database),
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

  Future<bool> _writeField(BridgeMutation change) =>
      _table.write(change).then((_) {
        if (mounted) unawaited(_read());
        return true;
      }, onError: (Object _) => false);

  Future<void> _setSeveral(BridgeField field, bool several) async {
    if (several == field.several) return;
    if (several) {
      await _writeField(
        _table.change(.setFieldSeveral, field: field.id, on: true),
      );
      return;
    }
    _fieldMenus.close();
    while (true) {
      if (!mounted) return;
      final database = _database;
      final current = database?.fields.byId(field.id);
      if (database == null || current == null || !current.several) return;
      final rest = await askOneValue(
        context,
        _data(database, _cells.numbers, _cells.days),
        current,
      );
      if (!mounted || rest == null) return;
      if (await _confirmedField(
        _table.change(
          .setFieldSeveral,
          field: field.id,
          text: rest.field,
          named: [rest.mark],
        ),
      )) {
        return;
      }
    }
  }

  Future<bool> _confirmedField(BridgeMutation change) async {
    try {
      final applied = await _table.write(change);
      if (mounted) await _readToEnd();
      return applied.action.isNotEmpty;
    } on Object {
      return true;
    }
  }

  Future<bool> _removeField(BridgeField field, [BridgeOption? option]) async {
    BridgeAnswer? read;
    try {
      read = await _fieldValues(field.id, filled: false);
    } on Object catch (error) {
      _report(error);
      return false;
    }
    while (true) {
      if (!mounted) return false;
      final current = _database?.fields.byId(field.id);
      if (current == null) return false;
      final chosen = current.options.byId(option?.id);
      if (option != null && chosen == null) return false;
      final accepted = chosen == null
          ? await confirmDeleteField(context, current, read?.count)
          : await confirmRemoveOption(context, chosen, changed: read == null);
      if (!mounted || !accepted) return false;
      if (await _confirmedField(
        _table.change(
          chosen == null ? .removeField : .removeOption,
          field: current.id,
          option: chosen?.id,
          named: read != null
              ? [read.text!]
              : [chosen?.id ?? current.id, chosen?.name ?? current.name],
        ),
      )) {
        return true;
      }
      read = null;
    }
  }

  Future<BridgeApplied> _addFieldWrite(String text, FieldKind kind) => _table
      .write(_table.change(.addField, text: text, fieldKind: kind, last: true));

  TableData? _dataOf(BridgeRow row) => switch (_database) {
    final database? => _data(database, _cells.numbers, _cells.days).of(row),
    null => null,
  };

  void _report(Object error) {
    if (mounted) _state.readFailed(error);
  }

  Future<void> _readLinks(BridgeDatabase? database) async {
    for (final field in database?.fields ?? const <BridgeField>[]) {
      final target = field.link;
      if (field.kind != .link || target == null) continue;
      final shown = (await _state.read(query(.database, block: target)))
          .database;
      if (shown == null) continue;
      _linkedFields[field.id] = linkedSuggestions(shown);
    }
  }

  Future<void> _read() => _lastRead = _readShown();

  Future<void> _readToEnd() async {
    var read = _read();
    await read;
    while (read != _lastRead) {
      await (read = _lastRead);
    }
  }

  Future<void> _readShown() async {
    final read = ++_reads;
    try {
      final opening =
          _rows.count == null &&
          _shownTab.layout == .table &&
          _rowsSetup.sorts.isEmpty &&
          _rowsSetup.filters.isEmpty &&
          _rowsSetup.grouped == null &&
          _search.isEmpty;
      final answer = await _state.read(
        _overTables
            ? query(.joinedTables, page: _page, view: widget.view.id)
            : query(
                .database,
                block: _block,
                page: opening ? _page : null,
                limit: windowItems,
              ),
      );
      if (!mounted || read != _reads) return;
      final joined = answer.joined;
      final database = joined == null
          ? answer.database
          : joined.tables.isEmpty && !joined.incomplete
          ? null
          : BridgeDatabase(
              name: widget.view.title,
              fields: [for (final column in joined.columns) column.field],
            );
      if (_fieldAdded case final field?) {
        if (database?.fields.any((shown) => shown.id == field) ?? false) {
          _fieldAdded = null;
          _toLastField = true;
        } else if (read > _readsAtFieldAdd) {
          _fieldAdded = null;
        }
      }
      _update(() {
        if (opening && joined == null) _rows.opening(answer);
        _database = database;
        _joinedTables.value = joined;
        _read1 = true;
        _revision++;
      });
      _fieldMenus.read();
      if (_fieldAdded == null && database?.fields.byId(_naming) == null) {
        _naming = null;
      }
      if (joined == null) {
        unawaited(_readLinks(database));
      } else {
        _followTables(joined);
      }
      _cells.relocate(_indexOf);
    } on Object catch (error) {
      if (read > _readsAtRowAdd) _rowAdded = false;
      if (read > _readsAtFieldAdd) _fieldAdded = null;
      _report(error);
      return;
    }
    if (_database == null) return;
    unawaited(_readHeld());
    await _rows.reread();
    if (mounted && _rowAdded && _rowsWriting == 0 && read > _readsAtRowAdd) {
      _rowAdded = false;
      _update(() => _toLastRow = true);
    }
  }

  Future<void> _readHeld() async {
    try {
      final held = await _state.workspace.heldRows(table: _block);
      if (!mounted || held.isEmpty && _heldRows.isEmpty) return;
      _update(() => _heldRows = {for (final row in held) row.row: row});
    } on Object catch (error) {
      _report(error);
    }
  }

  void _showHeld(BridgeHeldRow held) => unawaited(
    showHeldRow(
      context,
      state: _state,
      table: _block,
      held: held,
      database: _database!,
      textOf: _heldText,
    ),
  );

  String _heldText(BridgeField field, BridgeCell cell) =>
      cellPlainText(field, cell, _cells.numbers, shownDays(_cells.days));

  Widget _modelLine(BridgeDatabase database, [Widget? note]) => TableModelLine(
    state: _state,
    table: _block,
    database: database,
    revision: _revision,
    held: _heldRows.values.toList(),
    onHeld: _showHeld,
    note: note,
  );

  Future<void> _write(BridgeMutation change) =>
      _table.write(change).then((_) {}, onError: (Object _) {});
}
