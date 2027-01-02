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
      BridgeResource(kind: .table, block: table.id),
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
        .setViewTables,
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
        _writeField(_viewChange(.nameColumn, column: field.id, text: '')),
      );
    },
    onClose: _fieldMenus.back,
    onSort: (descending) {
      _fieldMenus.close();
      _setSorts((_) => [BridgeSort(field: field.id, descending: descending)]);
    },
    onFields: () {
      _fieldMenus.close();
      _openFields(field.id);
    },
    onSelect: () => _fieldMenus.selectOpen(field),
    onHide: () {
      _fieldMenus.close(drop: true);
      unawaited(_writeField(_viewChange(.showColumn, column: field.id)));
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

  TableData get _dataNow => _data(_database!, _cells.numbers, _cells.days);

  String? _groupRefusal(String line, RowGroup onto) =>
      switch (_rowNamed(line)) {
        final dragged? => _dataNow.refusalOf(
          dragged,
          _regroupings(line, dragged, onto, inside: true),
        ),
        null => null,
      };

  String? _rowRefusal(String line, int index) => switch (_groupsAt(index)) {
    final onto? => _groupRefusal(line, onto),
    null => null,
  };

  RowGroup? _groupsAt(int index) {
    final (row, group) = (_rows.at(index), _rows.groupAt(index));
    if (row == null || group == null) return null;
    final sub = group.sub;
    return (
      group: _heldBy(row, _grouping, group.group),
      sub: sub == null ? null : _heldBy(row, _splitting, sub),
    );
  }

  BridgeCell _heldBy(BridgeRow row, BridgeField? field, BridgeCell shown) =>
      field == null || field.several || field.kind == .date
      ? shown
      : _dataNow.groupIn(row, field) ?? emptyValue;

  List<Regrouping> _regroupings(
    String line,
    BridgeRow dragged,
    RowGroup onto, {
    bool inside = false,
  }) {
    final shown = switch (_indexOf(line)) {
      final index? => _rows.groupAt(index),
      null => null,
    };
    return [
      for (final (field, from, value) in [
        (_grouping, shown?.group, onto.group),
        (_splitting, shown?.sub, onto.sub),
      ])
        if (field != null && from != null && value != null)
          if (!(inside && sameGroup(from, value)) &&
              !sameGroup(_heldBy(dragged, field, from), value))
            _dataNow.intoGroup(dragged, field, from, value),
    ];
  }

  Future<void> _insertInto(JoinedData data, String? after) async {
    final above = after == null ? null : _rowNamed(after);
    final table = (above ?? _rows.at(0))?.table ?? _block;
    final filters = _liveFilters;
    try {
      await data.addTo(
        table,
        data.cellsFor(table, _state.newRowValues(filters)) ?? const {},
        filters,
        after: above,
      );
    } on Object catch (_) {}
  }

  Widget _newLine(List<BridgeField> fields, List<double> widths) {
    final data = _joinedNow;
    if (data == null) return _NewRow(onTap: () => unawaited(_addRow()));
    final filters = _liveFilters;
    final offered = data.offered(filters, _state.newRowValues(filters));
    if (_entering && offered.isNotEmpty) {
      return NewRowEntry(
        data: data,
        offered: offered,
        filters: filters,
        widths: (widths.first, FieldKind.select.rules.width),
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
        behavior: .opaque,
        onTap: offered.isEmpty ? null : () => _update(() => _entering = true),
        child: Container(
          height: WsMetrics.rowTable,
          padding: const .symmetric(horizontal: 10),
          child: NewRowButton(data: data, offered: offered.keys),
        ),
      ),
    );
  }
}
