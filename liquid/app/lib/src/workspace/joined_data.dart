import '../rust/api/database.dart';
import '../rust/api/joined.dart';
import '../rust/api/workspace.dart';
import 'cell_values.dart';
import 'lookup.dart';
import 'table_data.dart';
import 'table_groups.dart';
import 'workspace_state.dart';

const tableColumn = '00000000000000000000000000000001';

extension JoinedColumns on BridgeJoinedTables {
  BridgeJoinedColumn? column(String? id) =>
      columns.where((column) => column.field.id == id).firstOrNull;

  BridgeJoinedTable? table(String? id) =>
      tables.where((table) => table.id == id).firstOrNull;

  List<BridgeField> get shownFields => [
    for (final column in columns)
      if (column.shown) column.field,
  ];
}

class JoinedData extends TableData {
  JoinedData(
    super.views,
    super.block, {
    required this.view,
    required this.joined,
    required super.numbers,
    required super.days,
  }) : super(
         database: BridgeDatabase(name: '', fields: joined.shownFields),
       );

  @override
  final String view;
  final BridgeJoinedTables joined;

  @override
  late final cardable = [
    for (final field in database.fields)
      if (field.id != tableColumn) field,
  ];

  late final _tables = {
    for (final table in joined.tables)
      table.id: _tableOf(table.id, table.name, table.fields),
  };

  late final _native = {
    for (final column in joined.columns)
      for (final member in column.members)
        (member.table, column.field.id): ?joined
            .table(member.table)
            ?.fields
            .byId(member.field),
  };

  TableData _tableOf(String id, String name, List<BridgeField> fields) =>
      TableData(
        views,
        id,
        database: BridgeDatabase(name: name, fields: fields),
        numbers: numbers,
        days: days,
      );

  late final namesTables = joined.column(tableColumn)?.shown ?? true;

  String nameOf(String? table) => titled(joined.table(table)?.name);

  TableData table(String id) =>
      _tables[id] ?? _tableOf(id, '', const <BridgeField>[]);

  BridgeField? nativeOf(String table, String column) =>
      _native[(table, column)];

  @override
  TableData of(BridgeRow row) => table(row.table ?? block);

  @override
  BridgeField? fieldIn(BridgeRow row, BridgeField column) =>
      nativeOf(row.table ?? block, column.id);

  @override
  BridgeCell? valueIn(BridgeRow row, BridgeField column) =>
      column.id == tableColumn
      ? textValue(BridgeCellKind.select, row.table ?? block)
      : super.valueIn(row, column);

  @override
  BridgeCell? groupIn(BridgeRow row, BridgeField column) {
    final held = valueIn(row, column);
    final several = held?.kind == BridgeCellKind.options;
    if (!several && held?.kind != BridgeCellKind.select ||
        column.id == tableColumn) {
      return held;
    }
    final ids = heldValues(held);
    final values = {
      for (final member
          in joined.column(column.id)?.values ?? const <BridgeValueMember>[])
        if (member.table == row.table && ids.contains(member.option))
          member.value,
    };
    if (values.isEmpty) return null;
    return several
        ? optionsValue([...values])
        : textValue(BridgeCellKind.select, values.first);
  }

  @override
  Map<String, BridgeOption> optionsIn(BridgeRow row, BridgeField column) =>
      column.id == tableColumn ? options : super.optionsIn(row, column);

  BridgeCell? cellFor(String table, BridgeField column, BridgeCell group) {
    if (column.id == tableColumn) {
      return group.text == table ? emptyValue : null;
    }
    final native = nativeOf(table, column.id);
    if (group.kind == BridgeCellKind.empty) return emptyValue;
    if (native == null || native.kind == BridgeFieldKind.formula) return null;
    if (group.kind == BridgeCellKind.options) {
      final options = [
        for (final value in group.options)
          ?cellFor(
            table,
            column,
            textValue(BridgeCellKind.select, value),
          )?.text,
      ];
      return options.length == group.options.length
          ? optionsValue(options)
          : null;
    }
    if (group.kind != BridgeCellKind.select) {
      return native.kind == column.kind ? group : null;
    }
    final option = joined
        .column(column.id)
        ?.values
        .where((member) => member.table == table && member.value == group.text)
        .firstOrNull
        ?.option;
    return option == null ? null : textValue(BridgeCellKind.select, option);
  }

  @override
  String? refusal(
    BridgeRow row,
    BridgeField column,
    BridgeCell group, {
    BridgeCell? from,
  }) {
    final table = row.table ?? block;
    if (standsIn(groupIn(row, column), group)) return null;
    if (column.id == tableColumn) return 'A row cannot change its Table';
    final native = nativeOf(table, column.id);
    if (native?.kind == BridgeFieldKind.formula) {
      return '${titled(column.name)} is computed in ${nameOf(table)}';
    }
    if (native == null) {
      return '${nameOf(table)} has no field “${titled(column.name)}”';
    }
    if (cellFor(table, column, group) != null) {
      return stays(row, column, group, from);
    }
    final name = column.options
        .where((option) => option.id == group.text)
        .firstOrNull
        ?.name;
    return '${nameOf(table)} has no “${titled(name)}”';
  }

  bool mixesCurrencies(String column) =>
      {
        for (final table in joined.tables)
          if (nativeOf(table.id, column)?.format case BridgeNumberFormat(
            style: BridgeNumberStyle.currency,
            :final currency,
          ))
            currency,
      }.length >
      1;

  Map<String, BridgeCell>? titleFor(String table, String title) {
    final field = _titleOf(table);
    final cell = switch (field?.kind) {
      BridgeFieldKind.text => textValue(BridgeCellKind.text, title),
      BridgeFieldKind.number => switch (numbers.tryParse(title)) {
        final number? => numberValue(number),
        null => null,
      },
      BridgeFieldKind.date => switch (parseDay(title, days)) {
        final day? => textValue(BridgeCellKind.date, storedDays.format(day)),
        null => null,
      },
      BridgeFieldKind.select => switch (field!.options
          .where((option) => option.name.toLowerCase() == title.toLowerCase())
          .firstOrNull) {
        final option? => textValue(BridgeCellKind.select, option.id),
        null => null,
      },
      _ => null,
    };
    return cell == null ? null : {field!.id: cell};
  }

  String titleRefusal(String table) {
    final field = _titleOf(table);
    final takes = switch (field?.kind) {
      BridgeFieldKind.number => 'a number',
      BridgeFieldKind.date => 'a date',
      BridgeFieldKind.select => 'one of its values',
      _ => 'no text',
    };
    return '“${titled(field?.name)}” in ${nameOf(table)} takes $takes';
  }

  BridgeField? _titleOf(String table) =>
      this.table(table).database.fields.firstOrNull;

  Map<String, Map<String, BridgeCell>> offered(
    Map<String, List<BridgeCell>> wanted,
  ) => {
    for (final table in joined.tables) table.id: ?cellsFor(table.id, wanted),
  };

  Map<String, BridgeCell>? cellsFor(
    String table,
    Map<String, List<BridgeCell>> wanted,
  ) {
    final cells = <String, BridgeCell>{};
    for (final MapEntry(key: id, value: groups) in wanted.entries) {
      final column = joined.column(id)?.field;
      if (column == null) continue;
      final cell = groups
          .map((group) => cellFor(table, column, group))
          .nonNulls
          .firstOrNull;
      if (cell == null) return null;
      if (cell.kind == BridgeCellKind.empty) continue;
      cells[nativeOf(table, id)!.id] = cell;
    }
    return cells;
  }

  static Map<String, List<BridgeCell>> wanted(List<BridgeFilter> filters) => {
    for (final filter in filters)
      if (filledBy(filter) case final cells when cells.isNotEmpty)
        filter.field: cells,
  };

  BridgeMutation changeView(
    BridgeMutationKind kind, {
    String? table,
    String? field,
    String? column,
    String? option,
    String? value,
    List<String> values = const [],
    List<String> tables = const [],
    BridgeFieldKind? fieldKind,
    String? text,
    bool on = false,
  }) => mutation(
    kind,
    page: views.page,
    view: view,
    block: table,
    field: field,
    column: column,
    option: option,
    value: value,
    values: values,
    tables: tables,
    fieldKind: fieldKind,
    text: text,
    on: on,
  );

  Future<String?> addEverywhere(
    String name,
    BridgeFieldKind kind, [
    List<String> options = const [],
  ]) async {
    final tables = [for (final table in joined.tables) table.id];
    final added = await write(
      changeView(
        BridgeMutationKind.addColumn,
        tables: tables,
        text: name,
        fieldKind: kind,
      ),
    );
    final told = await read(
      query(BridgeQueryKind.joinedTables, page: views.page, view: view),
    );
    final made = BridgeColumnMember(table: tables.last, field: added.field!);
    final column = told.joined?.columns
        .where((column) => column.members.contains(made))
        .firstOrNull;
    for (final BridgeColumnMember(:table, :field)
        in column?.members ?? const <BridgeColumnMember>[]) {
      for (final (color, name) in options.indexed) {
        await write(
          mutation(
            BridgeMutationKind.addOption,
            block: table,
            field: field,
            text: name,
            color: color,
          ),
        );
      }
    }
    return column?.field.id;
  }

  Future<BridgeApplied> addField(String table, BridgeField column) => write(
    changeView(
      BridgeMutationKind.addColumn,
      tables: [table],
      text: column.name,
      fieldKind: column.kind,
      column: column.id,
    ),
  );

  Future<String> addTo(
    String table,
    Map<String, BridgeCell> cells,
    List<BridgeFilter> filters, {
    BridgeRow? after,
    bool last = false,
  }) async {
    final added = await write(
      mutation(
        BridgeMutationKind.addViewRow,
        page: views.page,
        view: view,
        block: table,
        after: after?.id,
        afterTable: after?.table,
        last: last,
        cells: [
          for (final MapEntry(key: field, value: cell) in cells.entries)
            BridgeFieldCell(field: field, value: cell),
        ],
      ),
    );
    await this.table(table).linkHere(added.row!, [
      for (final filter in filters)
        if (filter.matches == BridgeMatch.thisRow)
          if (nativeOf(table, filter.field) case final field?)
            BridgeFilter(field: field.id, matches: BridgeMatch.thisRow),
    ]);
    return added.row!;
  }

  Future<void> move(
    BridgeRow row, {
    BridgeRow? after,
    BridgeField? column,
    BridgeCell? group,
    BridgeCell? from,
  }) {
    final table = row.table ?? block;
    final cell = column == null || group == null
        ? null
        : cellFor(table, column, group);
    return write(
      mutation(
        BridgeMutationKind.moveViewRow,
        page: views.page,
        view: view,
        block: table,
        row: row.id,
        after: after?.id,
        afterTable: after?.table,
        field: cell == null ? null : nativeOf(table, column!.id)?.id,
        cell: cell,
        from: cell == null || from == null || !column!.several
            ? null
            : cellFor(table, column, from),
      ),
    );
  }

  @override
  Future<void> regroup(
    BridgeRow row,
    BridgeField column,
    BridgeCell group, {
    BridgeCell? from,
  }) {
    final table = row.table ?? block;
    final field = nativeOf(table, column.id);
    final cell = cellFor(table, column, group);
    if (field == null || cell == null) return Future.value();
    return this
        .table(table)
        .regroup(
          row,
          field,
          cell,
          from: from == null ? null : cellFor(table, column, from),
        );
  }
}
