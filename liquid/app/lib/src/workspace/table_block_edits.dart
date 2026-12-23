part of 'table_block.dart';

extension _TableBlockEdits on _TableBlockState {
  void _panelOutOfView() {
    if (!_panel.isShowing || _fieldsWriting > 0) return;
    afterBuild(() {
      if (!_sideways.hasClients) return;
      final position = _sideways.position;
      if (position.pixels <= position.maxScrollExtent - _addWidth) {
        _closePanel();
      }
    });
  }

  void _closePanel() {
    if (_scrollingItself) return;
    if (_panel.isShowing) _panel.hide();
    _fieldMenus.close();
  }

  Future<void> _insertRow(String? after) async {
    if (_joinedNow case final data?) return _insertInto(data, after);
    try {
      final added = await _table.write(_table.change(.addRow, after: after));
      await _takeFilterValue(added.row!);
    } on Object catch (_) {}
  }

  BridgeRow? _rowNamed(String row) {
    final index = _indexOf(row);
    return index == null ? null : _rows.at(index);
  }

  Future<void> _rowDropped(String row, int rowIndex) async {
    final target = _rows.at(rowIndex);
    final dragged = _rowNamed(row);
    if (target == null || dragged == null || rowKey(target) == row) return;
    if (_joinedNow case final data?) {
      return _movedInView(data, dragged, target, rowIndex);
    }
    final grouped = _grouping;
    final value = grouped == null
        ? null
        : cellOf(target, grouped.id) ?? emptyValue;
    final regroup =
        grouped != null &&
        value != null &&
        !sameGroup(cellOf(dragged, grouped.id) ?? emptyValue, value);
    try {
      final after = rowIndex == 0 ? null : await _rows.load(rowIndex - 1);
      final moves = _liveSorts.isEmpty && after?.id != row;
      if (!moves) {
        if (regroup) await _setCell(dragged, grouped, value);
        return;
      }
      await _write(
        _table.change(
          .moveRow,
          row: row,
          after: after?.id,
          field: regroup ? grouped.id : null,
          cell: regroup ? value : null,
        ),
      );
    } on Object catch (_) {}
  }

  Future<void> _groupDropped(String row, BridgeCell value) async {
    final grouped = _grouping;
    final dragged = _rowNamed(row);
    if (grouped == null || dragged == null) return;
    if (_joinedNow case final data?) {
      if (data.refusal(dragged, grouped, value) == null) {
        data.regroup(dragged, grouped, value).ignore();
      }
      return;
    }
    if (sameGroup(cellOf(dragged, grouped.id) ?? emptyValue, value)) return;
    try {
      await _setCell(dragged, grouped, value);
    } on Object catch (_) {}
  }

  Future<void> _removeRow(String row) async {
    if (_rowNamed(row) case final shown?) {
      await deleteRow(
        context,
        TableWriter(widget.views, shown.table ?? _block),
        shown,
      );
    }
  }

  Future<void> _moveRow(String row) async {
    if (_rowNamed(row) case final shown?) {
      await moveRows(context, _state, shown.table ?? _block, [shown.id]);
    }
  }

  void _openRow(String key, {bool aside = false}) {
    final (row, database) = (_rowNamed(key), _database);
    if (row == null || database == null) return;
    unawaited(
      _data(database, _cells.numbers, _cells.days).open(row, aside: aside),
    );
  }

  Future<void> _takeFilterValue(String row) async {
    for (final filter in _liveFilters) {
      if (filter
          case BridgeFilter(:final field, :final matches, value: final value?)
          when (matches == .is_ || matches == .contains) &&
              (value.kind != .checkbox || value.checked) &&
              _database?.fields.byId(field)?.kind != .id) {
        await _table.setCell(row, field, value);
      }
    }
    await _table.linkHere(row, _liveFilters);
  }

  Future<String> _addOption(
    BridgeRow row,
    BridgeField field,
    String name,
    int color,
  ) async {
    final table = TableWriter(widget.views, row.table ?? _block);
    final added = await table.write(
      table.change(.addOption, field: field.id, text: name, color: color),
    );
    return added.option!;
  }

  Future<void> _addRow() async {
    if (_overTables) return _update(() => _entering = true);
    _rowsWriting++;
    try {
      final added = await _table.write(_table.change(.addRow, last: true));
      _rowAdded = true;
      await _takeFilterValue(added.row!);
    } on Object catch (_) {
    } finally {
      _rowsWriting--;
      _readsAtRowAdd = _reads;
      if (_rowAdded && _rowsWriting == 0 && mounted) unawaited(_read());
    }
  }

  void _togglePanel() {
    if (_overTables) return _openFields();
    if (_panel.isShowing) return _panel.hide();
    _fieldMenus.close();
    _panelOpened++;
    final box = _plusKey.currentContext?.findRenderObject();
    _update(
      () => _panelAt = box is RenderBox
          ? box.localToGlobal(.zero) & box.size
          : null,
    );
    _panel.show();
  }

  void _menusChanged() {
    if (mounted) _update(() {});
  }

  NewId? _newId() {
    final fields = _database?.fields;
    if (fields == null || fields.any((field) => field.kind == .id)) {
      return null;
    }
    return NewId(
      fields: fields,
      offer: (prefix) async =>
          (await _state.read(query(.idOffer, block: _block, search: prefix)))
              .idOffer!,
      onAdd: _addId,
    );
  }

  Future<void> _addId(String name, String prefix, String? numbers) async {
    await _table.ask(
      _table.change(.addIdField, text: name, prefix: prefix, field: numbers),
    );
    if (!mounted) return;
    _panel.hide();
    if (_sideways.hasClients) _silently(() => _sideways.jumpTo(0));
  }

  Future<void> _addField(String name, BridgeFieldKind kind) async {
    final opened = _panelOpened;
    final BridgeApplied added;
    _fieldsWriting++;
    try {
      added = await _addFieldWrite(name, kind);
    } finally {
      _fieldsWriting--;
      if (mounted && _panel.isShowing) _update(() {});
    }
    if (!mounted) return;
    if (opened == _panelOpened) _panel.hide();
    if (_database?.fields.any((field) => field.id == added.field) ?? false) {
      _update(() => _toLastField = true);
    } else {
      _fieldAdded = added.field;
      _readsAtFieldAdd = _reads;
      unawaited(_read());
    }
  }
}
