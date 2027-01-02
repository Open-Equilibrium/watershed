part of 'table_block.dart';

extension _TableBlockEdits on _TableBlockState {
  void _closeFieldMenu() {
    if (_scrollingItself) return;
    _fieldMenus.close();
  }

  Future<void> _insertRow(String? after) async {
    if (_joinedNow case final data?) return _insertInto(data, after);
    await _addRow(after: after, field: null, last: false);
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

  Future<String?> _addRow({
    String? after,
    int? field = 0,
    bool edit = true,
    bool last = true,
    (BridgeField, UnsentText)? draft,
  }) async {
    if (_overTables) {
      _update(() => _entering = true);
      return null;
    }
    final inputs = _state.pendingPlacementsDropped.value;
    final column = field == null || field < 0
        ? null
        : _fields.elementAtOrNull(field)?.id;
    final data = _dataNow;
    final cells = {for (final cell in _newRowCells()) cell.field: cell.value};
    if (draft case (final field, final entry)) {
      final named = data.entryFor(_block, entry.text, field);
      if (named == null) throw data.entryRefusal(_block, field);
      final target = entry.target!;
      if (entry.from != null) {
        return _state.pendingValues.after(target.id, (row) async {
          if (row == null) throw 'The preceding row was not saved.';
          await data.write(
            data.change(
              .setCell,
              row: row,
              field: field.id,
              cell: named[field.id],
              from: entry.from as BridgeCell?,
            ),
            inTurn: true,
          );
          target.cells.addAll(named);
          return row;
        });
      }
      cells.addAll(named);
      target.cells.addAll(cells);
    }
    final above = after == null ? null : _rowNamed(after);
    if (after != null && above == null) return null;
    String row;
    try {
      row = await data.addTo(
        _block,
        cells,
        const [],
        after: above,
        last: last && above == null,
      );
    } on Object {
      if (draft != null) rethrow;
      return null;
    }
    if (mounted &&
        column != null &&
        inputs == _state.pendingPlacementsDropped.value) {
      _pending = (row: row, field: column, edit: edit);
      unawaited(_read());
    }
    return row;
  }

  void _rowPointed() {
    if (mounted) _point(() {});
  }

  void _menusChanged() {
    if (mounted) _update(() {});
  }
}
