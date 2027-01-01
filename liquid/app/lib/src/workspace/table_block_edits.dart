part of 'table_block.dart';

extension _TableBlockEdits on _TableBlockState {
  void _closeFieldMenu() {
    if (_scrollingItself) return;
    _fieldMenus.close();
  }

  Future<void> _insertRow(String? after) async {
    if (_joinedNow case final data?) return _insertInto(data, after);
    final above = after == null ? null : _rowNamed(after)?.id ?? after;
    try {
      await _filledRow(_table.change(.addRow, after: above));
    } on Object catch (_) {}
  }

  BridgeRow? _rowNamed(String row) {
    final index = _indexOf(row);
    return index == null ? null : _rows.at(index);
  }

  Future<void> _rowDropped(String line, int rowIndex) async {
    final target = _rows.at(rowIndex);
    final dragged = _rowNamed(line);
    if (target == null || dragged == null || _rows.keyAt(rowIndex) == line) {
      return;
    }
    final data = _dataNow;
    final changes = switch (_groupsAt(rowIndex)) {
      final onto? => _regroupings(line, dragged, onto),
      null => const <Regrouping>[],
    };
    if (data.refusalOf(dragged, changes) case final reason?) {
      return _state.report(reason);
    }
    try {
      final revision = _queryRevision;
      final after = rowIndex == 0 ? null : await _rows.load(rowIndex - 1);
      if (!mounted) return;
      if (revision != _queryRevision || rowIndex > 0 && after == null) {
        return _state.report(
          'Liquid did not move the row: the rows changed meanwhile. Try again.',
        );
      }
      final stays = after != null && rowKey(after) == rowKey(dragged);
      if (_liveSorts.isNotEmpty || stays) {
        await data.regroup(dragged, changes);
      } else {
        await data.move(dragged, after: Future.value(after), changes: changes);
      }
    } on Object catch (_) {}
  }

  Future<void> _groupDropped(
    String line,
    RowGroup onto, {
    String? unseen,
  }) async {
    final dragged = _rowNamed(line);
    if (dragged == null) return;
    final changes = _regroupings(line, dragged, onto, inside: true);
    if (_dataNow.refusalOf(dragged, changes) case final reason?) {
      return _state.report(reason);
    }
    try {
      await (unseen == null
          ? _dataNow.regroup(dragged, changes)
          : _dataNow.regroupUnseen(dragged, changes, unseen));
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

  Future<String> _filledRow(BridgeMutation add) => _table.addRow(
    add,
    cells: {
      for (final MapEntry(key: field, value: values)
          in _state.newRowValues(_liveFilters).entries)
        if (_database?.fields.byId(field)?.kind case final kind
            when kind != .id && !(kind?.fromHistory ?? false))
          field: values.first,
    },
    filters: _liveFilters,
  );

  Future<void> _addRow({
    String? after,
    int field = 0,
    String? typed = '',
  }) async {
    if (_overTables) return _update(() => _entering = true);
    _rowsWriting++;
    final focus = FocusManager.instance;
    final from = focus.primaryFocus;
    final column = _fields.elementAtOrNull(field)?.id;
    final above = after == null ? null : _rowNamed(after)?.id ?? after;
    try {
      final row = await _filledRow(
        _table.change(.addRow, after: above, last: above == null),
      );
      _rowAdded = true;
      _pending = (
        row: row,
        show: (at) {
          if (focus.primaryFocus != from &&
              !(typed == null && _cells.cellsFocus.hasPrimaryFocus)) {
            return _cells.cancelNew();
          }
          final index = _fields.indexWhere((f) => f.id == column);
          if (index < 0) return _cells.cancelNew();
          _cells.enter(at, index, typed);
        },
      );
    } on Object catch (_) {
      _cells.cancelNew();
    } finally {
      _rowsWriting--;
      _readsAtRowAdd = _reads;
      if (_rowAdded && _rowsWriting == 0 && mounted) unawaited(_read());
    }
  }

  void _rowPointed() {
    if (mounted) _point(() {});
  }

  void _menusChanged() {
    if (mounted) _update(() {});
  }
}
