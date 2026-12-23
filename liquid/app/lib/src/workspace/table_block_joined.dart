part of 'table_block.dart';

extension _TableBlockJoined on _TableBlockState {
  int? _indexOf(String row) => _rows.indexOf(row);

  JoinedData? get _joinedNow => switch (_joined) {
    final joined? => _joinedOf(joined, _cells.numbers, _cells.days),
    null => null,
  };

  JoinedData _joinedOf(
    BridgeJoinedTables joined,
    NumberFormat numbers,
    String days,
  ) {
    final held = _joinedData;
    if (held != null &&
        identical(held.joined, joined) &&
        held.numbers.locale == numbers.locale &&
        held.days == days) {
      return held;
    }
    return _joinedData = JoinedData(
      widget.views,
      _block,
      view: widget.view.id,
      joined: joined,
      numbers: numbers,
      days: days,
    );
  }

  void _followTables(BridgeJoinedTables joined) => _followedTables.sync([
    for (final table in joined.tables)
      BridgeResource(kind: BridgeResourceKind.table, block: table.id),
  ]);

  BridgeField? _nativeField(BridgeRow row, BridgeField column) =>
      switch (_joinedNow) {
        final data? => data.fieldIn(row, column),
        null => column,
      };

  bool _isAbsent(BridgeRow row, BridgeField column) =>
      _overTables &&
      column.id != tableColumn &&
      _nativeField(row, column) == null;

  BridgeMutation _viewChange(
    BridgeMutationKind kind, {
    String? column,
    String? text,
    bool on = false,
  }) => _joinedNow!.changeView(kind, column: column, text: text, on: on);

  Future<void> _chooseTables() async {
    final now = _overTables ? widget.view.tables : [_block];
    final chosen = await chooseTables(
      context,
      _state,
      page: _page,
      view: widget.view.id,
      now: now,
    );
    if (chosen == null || !mounted) return;
    await _write(
      mutation(
        BridgeMutationKind.setViewTables,
        page: _page,
        view: widget.view.id,
        tables: chosen,
      ),
    );
  }

  void _openFields([String? column, bool values = false]) {
    if (_joined == null) return;
    unawaited(
      showJoinedFields(
        context,
        title: widget.view.title,
        joined: _joinedTables,
        data: () => _joinedNow!,
        column: column,
        values: values,
      ),
    );
  }

  Widget _columnMenu(BridgeField field) => JoinedColumnMenu(
    field: field,
    name: _fieldMenus.name,
    fixed: field.id == _fields.first.id,
    named: _joined?.column(field.id)?.named ?? false,
    onOwnName: () {
      _fieldMenus.close(drop: true);
      unawaited(
        _writeField(
          _viewChange(
            BridgeMutationKind.nameColumn,
            column: field.id,
            text: '',
          ),
        ),
      );
    },
    onClose: _fieldMenus.close,
    onSort: (descending) {
      _fieldMenus.close();
      _setSorts((_) => [BridgeSort(field: field.id, descending: descending)]);
    },
    onFields: () {
      _fieldMenus.close();
      _openFields(field.id);
    },
    onHide: () {
      _fieldMenus.close(drop: true);
      unawaited(
        _writeField(
          _viewChange(BridgeMutationKind.showColumn, column: field.id),
        ),
      );
    },
  );

  Widget _missingField(BridgeRow row, BridgeField column) => MissingFieldMenu(
    data: _joinedNow!,
    table: row.table ?? _block,
    column: column,
    onClose: _cells.closeExplained,
    onChoose: () {
      _cells.closeExplained();
      _openFields(column.id);
    },
  );

  String? _groupRefusal(String row, BridgeCell value) {
    final (database, grouped, dragged) = (_database, _grouping, _rowNamed(row));
    if (database == null || grouped == null || dragged == null) return null;
    final from = _groupNamed(row);
    return from != null && sameGroup(from, value)
        ? null
        : _data(
            database,
            _cells.numbers,
            _cells.days,
          ).refusal(dragged, grouped, value, from: from);
  }

  BridgeCell? _valueAt(int index) {
    final (database, grouped, row) = (_database, _grouping, _rows.at(index));
    if (database == null || grouped == null || row == null) return null;
    return grouped.several
        ? _rows.groupAt(index)
        : _data(database, _cells.numbers, _cells.days).groupIn(row, grouped) ??
              emptyValue;
  }

  String? _rowRefusal(String row, int index) => switch (_valueAt(index)) {
    final group? => _groupRefusal(row, group),
    null => null,
  };

  BridgeCell? _groupNamed(String row) => switch (_indexOf(row)) {
    final index? => _rows.groupAt(index),
    null => null,
  };

  bool _leaves(String row, BridgeRow dragged, BridgeCell value) {
    final grouped = _grouping!;
    if (grouped.several) {
      final from = _groupNamed(row);
      return from == null || !sameGroup(from, value);
    }
    final held = _data(
      _database!,
      _cells.numbers,
      _cells.days,
    ).groupIn(dragged, grouped);
    return !sameGroup(held ?? emptyValue, value);
  }

  Future<void> _movedInView(
    JoinedData data,
    BridgeRow dragged,
    int rowIndex, {
    required String line,
  }) async {
    final grouped = _grouping;
    final value = _valueAt(rowIndex);
    final from = _groupNamed(line);
    final regroups =
        grouped != null && value != null && _leaves(line, dragged, value);
    if (regroups && data.refusal(dragged, grouped, value, from: from) != null) {
      return;
    }
    try {
      final after = rowIndex == 0 ? null : await _rows.load(rowIndex - 1);
      final stays = after != null && rowKey(after) == rowKey(dragged);
      if (_liveSorts.isNotEmpty || stays) {
        if (regroups) await data.regroup(dragged, grouped, value, from: from);
        return;
      }
      await data.move(
        dragged,
        after: after,
        column: regroups ? grouped : null,
        group: regroups ? value : null,
        from: regroups ? from : null,
      );
    } on Object catch (_) {}
  }

  Future<void> _insertInto(JoinedData data, String? after) async {
    final above = after == null ? null : _rowNamed(after);
    final table = (above ?? _rows.at(0))?.table ?? _block;
    final filters = _liveFilters;
    try {
      await data.addTo(
        table,
        data.cellsFor(table, JoinedData.wanted(filters)) ?? const {},
        filters,
        after: above,
      );
    } on Object catch (_) {}
  }

  Widget _newLine(List<BridgeField> fields, List<double> widths) {
    final data = _joinedNow;
    if (data == null) return _NewRow(onTap: () => unawaited(_addRow()));
    final filters = _liveFilters;
    final offered = data.offered(JoinedData.wanted(filters));
    if (_entering && offered.isNotEmpty) {
      return NewRowEntry(
        data: data,
        offered: offered,
        filters: filters,
        widths: (widths.first, _width(BridgeFieldKind.select)),
        onClose: () => _update(() => _entering = false),
        onAdded: () {
          if (!mounted) return;
          _rowAdded = true;
          _readsAtRowAdd = _reads;
          unawaited(_read());
        },
      );
    }
    return Semantics(
      button: true,
      enabled: offered.isNotEmpty,
      child: GestureDetector(
        behavior: HitTestBehavior.opaque,
        onTap: offered.isEmpty ? null : () => _update(() => _entering = true),
        child: Container(
          height: WsMetrics.rowTable,
          padding: const EdgeInsets.symmetric(horizontal: 10),
          child: NewRowButton(data: data, offered: offered.keys),
        ),
      ),
    );
  }
}
