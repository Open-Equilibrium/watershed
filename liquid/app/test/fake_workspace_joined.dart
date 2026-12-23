part of 'fake_workspace.dart';

const _tableColumn = '00000000000000000000000000000001';

class _Joined() {
  final fields = <(String, String), String>{};
  final options = <(String, String), String>{};
  final names = <String, String>{};
  final shown = <String, bool>{};
  final values = <String, List<String>>{};
  final order = <String>[];
}

String _plain(String name) => name.trim().toLowerCase();

extension JoinedFakes on FakeWorkspace {
  void showAgain(String page, BridgeView view) {
    views[page]!.add(view);
    _viewsChanged(page);
  }

  void nameDeletedTable(String page, String table) {
    closed.add(table);
    final view = views[page]!.first;
    views[page]!.first = _withView(view, tables: [...view.tables, table]);
    _viewsChanged(page);
  }
}

extension _FakeJoined on FakeWorkspace {
  BridgeApplied? _joinedMutation(BridgeMutation mutation) {
    if (mutation.kind == .setViewTables) {
      return _setViewTables(mutation);
    }
    final view = views[mutation.page]
        ?.where((view) => view.id == mutation.view)
        .firstOrNull;
    if (view == null || view.tables.isEmpty) return null;
    final joined = _joined.putIfAbsent(view.id, _Joined.new);
    final told = _resolved(view);
    BridgeJoinedColumn columnOf(String field) => told.columns.firstWhere(
      (column) => column.members.any(
        (member) => member.table == mutation.block && member.field == field,
      ),
      orElse: () => throw 'not found',
    );
    switch (mutation.kind) {
      case .joinField:
        for (final column in told.columns) {
          for (final member in column.members) {
            joined.fields[(member.table, member.field)] = column.field.id;
          }
        }
        final from = columnOf(mutation.field!);
        final to = mutation.column ?? '${mutation.block}/${mutation.field}';
        if (mutation.column == null) joined.shown[to] = from.shown;
        joined.fields.updateAll(
          (at, column) => at.$1 == mutation.block && column == to
              ? '${at.$1}/${at.$2}'
              : column,
        );
        joined.fields[(mutation.block!, mutation.field!)] = to;
      case .joinValue:
        for (final column in told.columns) {
          for (final member in column.values) {
            joined.options[(member.table, member.option)] = member.value;
          }
        }
        joined.options[(mutation.block!, mutation.option!)] =
            mutation.value ?? '${mutation.block}/${mutation.option}';
      case .nameColumn:
        mutation.text!.isEmpty
            ? joined.names.remove(mutation.column)
            : joined.names[mutation.column!] = mutation.text!;
      case .showColumn:
        joined.shown[mutation.column!] = mutation.on_;
      case .orderValues:
        joined.values[mutation.column!] = mutation.values;
      case .addColumn:
        String? made;
        var column = mutation.column;
        for (final table in mutation.tables) {
          made = _id();
          _setFields(table, [
            ...databases[table]!.fields,
            BridgeField(
              id: made,
              name: mutation.text!,
              kind: mutation.fieldKind!,
              options: const [],
              formula: '',
            ),
          ]);
          column ??= '${mutation.tables.first}/$made';
          joined.fields[(table, made)] = column;
          joined.shown[column] = true;
          _changed(_tableResource(table));
        }
        _viewsChanged(mutation.page);
        return _done(field: made);
      case .addViewRow:
        final order = _viewOrder(view);
        final row = _id();
        rows[mutation.block]!.add(
          BridgeRow(id: row, cells: mutation.cells, computed: const []),
        );
        _placed(joined, order, '${mutation.block}/$row', mutation);
        _changed(_tableResource(mutation.block));
        _viewsChanged(mutation.page);
        return _done(row: row);
      case .moveViewRow:
        final order = _viewOrder(view);
        final held = rows[mutation.block]!;
        final at = held.indexWhere((row) => row.id == mutation.row);
        if (at < 0) throw 'not found';
        if (mutation.cell != null) {
          _regroup(mutation);
          _changed(_tableResource(mutation.block));
        }
        final key = '${mutation.block}/${mutation.row}';
        _placed(joined, order..remove(key), key, mutation);
      default:
        return null;
    }
    _viewsChanged(mutation.page);
    return _done();
  }

  void _placed(
    _Joined joined,
    List<String> order,
    String key,
    BridgeMutation mutation,
  ) {
    _insertAfter(
      order,
      key,
      mutation.after == null
          ? null
          : '${mutation.afterTable}/${mutation.after}',
      last: mutation.last,
      idOf: (known) => known,
    );
    joined.order
      ..clear()
      ..addAll(order);
  }

  BridgeApplied _setViewTables(BridgeMutation mutation) {
    final page = views[mutation.page]!;
    final at = page.indexWhere((view) => view.id == mutation.view);
    if (at < 0) throw 'not found';
    final (view, chosen) = (page[at], mutation.tables);
    if (chosen.isEmpty || chosen.any((id) => !databases.containsKey(id))) {
      throw 'not found';
    }
    if (chosen.length == 1) {
      _joined.remove(view.id);
      page[at] = _withView(view, block: chosen.single, tables: const []);
    } else {
      if (view.tables.isEmpty) _joined[view.id] = _begun(view.block);
      page[at] = _withView(view, block: chosen.first, tables: chosen);
    }
    _viewsChanged(mutation.page);
    return _done();
  }

  _Joined _begun(String table) {
    final joined = _Joined();
    for (final field in databases[table]!.fields) {
      joined.fields[(table, field.id)] = field.id;
      joined.shown[field.id] = true;
      for (final option in field.options) {
        joined.options[(table, option.id)] = option.id;
      }
    }
    return joined;
  }

  BridgeJoinedTables _resolved(BridgeView view, [List<String>? chosen]) {
    final joined = view.tables.isEmpty
        ? _begun(view.block)
        : _joined[view.id] ?? _begun(view.block);
    final wanted = chosen == null || chosen.isEmpty ? view.tables : chosen;
    final tables = [
      for (final table in wanted)
        if (!closed.contains(table) && databases.containsKey(table)) table,
    ];
    final built = <(String, List<BridgeColumnMember>)>[];
    BridgeField fieldOf(BridgeColumnMember member) => databases[member.table]!
        .fields
        .firstWhere((field) => field.id == member.field);
    for (final table in tables) {
      final fields = databases[table]!.fields;
      final title = fields.title;
      for (final field in [?title, ...fields.besideTitle]) {
        final member = BridgeColumnMember(table: table, field: field.id);
        final placed = joined.fields[(table, field.id)];
        final at = field == title
            ? (built.isEmpty ? -1 : 0)
            : built.indexWhere(
                (column) =>
                    column.$1 != built.first.$1 &&
                    column.$2.every((known) => known.table != table) &&
                    fieldOf(column.$2.first).kind == field.kind &&
                    (placed == null
                        ? _plain(fieldOf(column.$2.first).name) ==
                              _plain(field.name)
                        : column.$1 == placed),
              );
        at < 0
            ? built.add((placed ?? '$table/${field.id}', [member]))
            : built[at].$2.add(member);
      }
    }
    final names = <String>{};
    final columns = <BridgeJoinedColumn>[];
    for (final (nth, (id, members)) in built.indexed) {
      final head = fieldOf(members.first);
      final (options, values) = _valuesOf(joined, id, members, fieldOf);
      final given = joined.names[id];
      final repeated = given == null && names.contains(_plain(head.name));
      final name =
          given ??
          (repeated
              ? '${head.name} (${databases[members.first.table]!.name})'
              : head.name);
      names.add(_plain(name));
      columns.add(
        BridgeJoinedColumn(
          field: BridgeField(
            id: id,
            name: name,
            kind: head.kind,
            options: options,
            formula: '',
            format: head.format,
            several: members.any((member) => fieldOf(member).several),
          ),
          members: members,
          values: values,
          shown: nth == 0 || (joined.shown[id] ?? false),
          named: given != null,
          check:
              repeated &&
              !members.any(
                (member) =>
                    joined.fields.containsKey((member.table, member.field)),
              ),
        ),
      );
      if (nth == 0) columns.add(_tablesColumn(joined, tables));
    }
    return BridgeJoinedTables(
      tables: [
        for (final table in tables)
          BridgeJoinedTable(
            id: table,
            name: databases[table]!.name,
            fields: databases[table]!.fields,
          ),
      ],
      columns: columns,
      incomplete: wanted.any(closed.contains),
    );
  }

  BridgeJoinedColumn _tablesColumn(_Joined joined, List<String> tables) =>
      BridgeJoinedColumn(
        field: BridgeField(
          id: _tableColumn,
          name: 'Table',
          kind: .select,
          options: [
            for (final (at, table) in tables.indexed)
              BridgeOption(id: table, name: databases[table]!.name, color: at),
          ],
          formula: '',
        ),
        members: const [],
        values: const [],
        shown: joined.shown[_tableColumn] ?? true,
        named: true,
        check: false,
      );

  (List<BridgeOption>, List<BridgeValueMember>) _valuesOf(
    _Joined joined,
    String column,
    List<BridgeColumnMember> members,
    BridgeField Function(BridgeColumnMember) fieldOf,
  ) {
    final options = <BridgeOption>[];
    final values = <BridgeValueMember>[];
    for (final member in members) {
      for (final option in fieldOf(member).options) {
        final placed = joined.options[(member.table, option.id)];
        final known = options
            .where(
              (known) => placed == null
                  ? _plain(known.name) == _plain(option.name)
                  : known.id == placed,
            )
            .firstOrNull;
        final id = known?.id ?? placed ?? '${member.table}/${option.id}';
        if (known == null) {
          options.add(
            BridgeOption(id: id, name: option.name, color: option.color),
          );
        }
        values.add(
          BridgeValueMember(value: id, table: member.table, option: option.id),
        );
      }
    }
    if (joined.values[column] case final order?) {
      int place(BridgeOption option) => switch (order.indexOf(option.id)) {
        -1 => order.length + options.indexOf(option),
        final at => at,
      };
      final placed = {for (final option in options) option: place(option)};
      options.sort((a, b) => placed[a]!.compareTo(placed[b]!));
    }
    return (options, values);
  }

  List<String> _viewOrder(BridgeView view) {
    final natural = [
      for (final table in view.tables)
        if (!closed.contains(table))
          for (final row in rows[table]!) '$table/${row.id}',
    ];
    final order = _joined[view.id]?.order ?? const <String>[];
    return [
      for (final key in order)
        if (natural.contains(key)) key,
      for (final key in natural)
        if (!order.contains(key)) key,
    ];
  }

  BridgeRow _nativeRow(String key) {
    final [table, ...rest] = key.split('/');
    final row = _withPage(
      rows[table]!.firstWhere((row) => row.id == rest.join('/')),
    );
    return BridgeRow(
      id: row.id,
      cells: row.cells,
      computed: row.computed,
      page: row.page,
      table: table,
    );
  }

  T _overTables<T>(
    BridgeQuery asked,
    T Function(BridgeQuery query, BridgeJoinedTables told) read,
  ) {
    final view = views[asked.page]!.firstWhere((view) => view.id == asked.view);
    final told = _resolved(view);
    BridgeCell joinedCell(BridgeJoinedColumn column, String table, cell) {
      String valueOf(String option) => column.values
          .firstWhere(
            (member) => member.table == table && member.option == option,
          )
          .value;
      return switch (cell.kind) {
        BridgeCellKind.select => selectCell(valueOf(cell.text)),
        BridgeCellKind.options => optionsCell([
          for (final option in cell.options) valueOf(option),
        ]),
        _ => cell,
      };
    }

    _mixed
      ..clear()
      ..addAll([
        for (final column in told.columns)
          if ({
                for (final member in column.members)
                  ?databases[member.table]!.fields
                      .firstWhere((field) => field.id == member.field)
                      .format
                      ?.currency,
              }.length >
              1)
            column.field.id,
      ]);
    databases[view.id] = BridgeDatabase(
      name: '',
      fields: [for (final column in told.columns) column.field],
    );
    rows[view.id] = [
      for (final key in _viewOrder(view))
        if (_nativeRow(key) case final row)
          BridgeRow(
            id: key,
            cells: [
              BridgeFieldCell(
                field: _tableColumn,
                value: selectCell(row.table!),
              ),
              for (final column in told.columns)
                for (final member in column.members)
                  if (member.table == row.table)
                    for (final cell in row.cells)
                      if (cell.field == member.field)
                        BridgeFieldCell(
                          field: column.field.id,
                          value: joinedCell(column, row.table!, cell.value),
                        ),
            ],
            computed: const [],
          ),
    ];
    try {
      return read(
        BridgeQuery(
          kind: asked.kind,
          page: asked.page,
          block: view.id,
          field: asked.field,
          start: asked.start,
          limit: asked.limit,
          sorts: asked.sorts,
          filters: asked.filters,
          within: asked.within,
          search: asked.search,
          totals: asked.totals,
          tables: const [],
        ),
        told,
      );
    } finally {
      _mixed.clear();
      databases.remove(view.id);
      rows.remove(view.id);
    }
  }

  List<BridgeGroup> _joinedGroups(BridgeQuery query) => [
    for (final group in _groups(query))
      BridgeGroup(
        value: group.value,
        count: group.count,
        rows: [for (final row in group.rows) _nativeRow(row.id)],
        totals: group.totals,
        again: group.again,
        spread: group.spread,
      ),
  ];

  BridgeConversion _conversion(BridgeQuery query) {
    final cells = [
      for (final row in rows[query.block]!)
        for (final cell in row.cells)
          if (cell.field == query.field) cell.value.text ?? '',
    ];
    final kept = [
      for (final text in cells)
        if (query.fieldKind == .number && double.tryParse(text) == null) text,
    ];
    return BridgeConversion(
      values: cells.length,
      fitting: cells.length - kept.length,
      kept: kept.toSet().take(3).toList(),
    );
  }
}
