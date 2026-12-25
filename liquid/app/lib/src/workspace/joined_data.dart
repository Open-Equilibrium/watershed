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

class JoinedData(
  super.views,
  super.block, {
  @override required final String view,
  required final BridgeJoinedTables joined,
  required super.numbers,
  required super.days,
}) extends TableData {
  this
    : super(
        database: BridgeDatabase(name: '', fields: joined.shownFields),
      );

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
      ? textValue(.select, row.table ?? block)
      : super.valueIn(row, column);

  @override
  BridgeCell? groupIn(BridgeRow row, BridgeField column) {
    final held = valueIn(row, column);
    final several = held?.kind == .options;
    if (!several && held?.kind != .select || column.id == tableColumn) {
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
        : textValue(.select, values.first);
  }

  BridgeCell? _leftBy(BridgeRow row, BridgeField column, BridgeCell from) {
    final table = row.table ?? block;
    if (from.kind != .select) return cellFor(table, column, from);
    final held = heldValues(valueIn(row, column));
    return optionsValue([
      for (final member
          in joined.column(column.id)?.values ?? const <BridgeValueMember>[])
        if (member.table == table &&
            member.value == from.text &&
            held.contains(member.option))
          member.option,
    ]);
  }

  @override
  Map<String, BridgeOption> optionsIn(BridgeRow row, BridgeField column) =>
      column.id == tableColumn ? options : super.optionsIn(row, column);

  BridgeCell? cellFor(String table, BridgeField column, BridgeCell group) {
    if (column.id == tableColumn) {
      return group.text == table ? emptyValue : null;
    }
    final native = nativeOf(table, column.id);
    if (native?.kind == .formula) return null;
    if (group.kind == .empty) return emptyValue;
    if (native == null) return null;
    if (group.kind == .links) {
      return group.links.every((link) => link.table == native.link)
          ? unnamed(group)
          : null;
    }
    if (group.kind == .options) {
      final options = [
        for (final value in group.options)
          ?cellFor(table, column, textValue(.select, value))?.text,
      ];
      return options.length == group.options.length
          ? optionsValue(options)
          : null;
    }
    if (group.kind != .select) {
      return native.kind == column.kind ? group : null;
    }
    final option = joined
        .column(column.id)
        ?.values
        .where((member) => member.table == table && member.value == group.text)
        .firstOrNull
        ?.option;
    return option == null ? null : textValue(.select, option);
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
    if (native?.kind == .formula) {
      return '${titled(column.name)} is computed in ${nameOf(table)}';
    }
    if (native == null) {
      return '${nameOf(table)} has no field “${titled(column.name)}”';
    }
    if (cellFor(table, column, group) != null) {
      return stays(row, column, group, from);
    }
    if (group.kind == .links) {
      return '“${titled(column.name)}” in ${nameOf(table)} links to another '
          'Table';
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
            style: .currency,
            :final currency,
          ))
            currency,
      }.length >
      1;

  Map<String, BridgeCell>? titleFor(String table, String title) {
    final field = _titleOf(table);
    final cell = switch (field?.kind) {
      .text => textValue(.text, title),
      .number => switch (numbers.tryParse(title)) {
        final number? => numberValue(number),
        null => null,
      },
      .date => switch (parseDay(title, days)) {
        final day? => textValue(.date, storedDays.format(day)),
        null => null,
      },
      .select => switch (field!.options
          .where((option) => option.name.toLowerCase() == title.toLowerCase())
          .firstOrNull) {
        final option? => textValue(.select, option.id),
        null => null,
      },
      _ => null,
    };
    return cell == null ? null : {field!.id: cell};
  }

  String titleRefusal(String table) {
    final field = _titleOf(table);
    final takes = switch (field?.kind) {
      .number => 'a number',
      .date => 'a date',
      .select => 'one of its values',
      _ => 'no text',
    };
    return '“${titled(field?.name)}” in ${nameOf(table)} takes $takes';
  }

  BridgeField? _titleOf(String table) =>
      this.table(table).database.fields.title;

  Map<String, Map<String, BridgeCell>> offered(
    Map<String, List<BridgeCell>> filtered, [
    Map<String, BridgeCell> grouped = const {},
  ]) => {
    for (final table in joined.tables)
      table.id: ?cellsFor(table.id, filtered, grouped),
  };

  Map<String, BridgeCell>? cellsFor(
    String table,
    Map<String, List<BridgeCell>> filtered, [
    Map<String, BridgeCell> grouped = const {},
  ]) {
    final cells = <String, BridgeCell>{};
    final wanted = {
      for (final MapEntry(key: id, :value) in filtered.entries)
        if (nativeOf(table, id)?.kind.serves(.write) ?? true) id: value,
      for (final MapEntry(key: id, :value) in grouped.entries) id: [value],
    };
    for (final MapEntry(key: id, value: values) in wanted.entries) {
      final column = joined.column(id)?.field;
      if (column == null) continue;
      final cell = values
          .map((value) => cellFor(table, column, value))
          .nonNulls
          .firstOrNull;
      if (cell == null) return null;
      if (cell.kind == .empty) continue;
      cells[nativeOf(table, id)!.id] = cell;
    }
    return cells;
  }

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
      changeView(.addColumn, tables: tables, text: name, fieldKind: kind),
    );
    final told = await read(query(.joinedTables, page: views.page, view: view));
    final made = BridgeColumnMember(table: tables.last, field: added.field!);
    final column = told.joined?.columns
        .where((column) => column.members.contains(made))
        .firstOrNull;
    for (final BridgeColumnMember(:table, :field)
        in column?.members ?? const <BridgeColumnMember>[]) {
      for (final (color, name) in options.indexed) {
        await write(
          mutation(
            .addOption,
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
      .addColumn,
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
        .addViewRow,
        page: views.page,
        view: view,
        block: table,
        after: after?.id,
        afterTable: after?.table,
        last: last,
        cells: fieldCells({
          ...cells,
          ...this.table(table).linkedHere([
            for (final filter in filters)
              if (filter.matches == .thisRow)
                if (nativeOf(table, filter.field) case final field?)
                  BridgeFilter(field: field.id, matches: .thisRow),
          ]),
        }),
      ),
    );
    return added.row!;
  }

  @override
  BridgeMutation moving(
    BridgeRow row,
    BridgeRow? after,
    List<Regrouping> changes,
  ) => mutation(
    .moveViewRow,
    page: views.page,
    view: view,
    block: row.table ?? block,
    row: row.id,
    after: after?.id,
    afterTable: after?.table,
    field: changes.firstOrNull?.field.id,
    cell: changes.firstOrNull?.value,
    from: changes.firstOrNull?.from,
    sub: regrouped(changes.elementAtOrNull(1)),
  );

  @override
  List<Regrouping>? ownChanges(BridgeRow row, List<Regrouping> changes) {
    final table = row.table ?? block;
    final own = [
      for (final (:field, :value, :from) in changes)
        if ((nativeOf(table, field.id), cellFor(table, field, value)) case (
          final native?,
          final cell?,
        ))
          (
            field: native,
            value: cell,
            from: from == null || !native.several
                ? null
                : _leftBy(row, field, from),
          ),
    ];
    return own.length == changes.length ? own : null;
  }
}
