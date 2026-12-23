import 'package:intl/intl.dart';

import '../rust/api/calculation.dart';
import '../rust/api/database.dart';
import '../rust/api/workspace.dart';
import 'cell_values.dart';
import 'lookup.dart';
import 'page_views.dart';
import 'pending_setup.dart';
import 'workspace_state.dart';

class TableWriter {
  const TableWriter(this.views, this.block);

  final PageViews views;
  final String block;

  String? get onPage => views.page.isEmpty ? null : views.page;

  BridgeMutation change(
    BridgeMutationKind kind, {
    String? row,
    String? field,
    BridgeCell? cell,
    BridgeCell? from,
    String? text,
    String? after,
    bool last = false,
    int color = 0,
    BridgeFieldKind? fieldKind,
    BridgeNumberFormat? format,
    String? option,
    String? link,
    bool on = false,
  }) => mutation(
    kind,
    page: views.page,
    block: block,
    row: row,
    field: field,
    cell: cell,
    from: from,
    text: text,
    after: after,
    last: last,
    color: color,
    fieldKind: fieldKind,
    format: format,
    option: option,
    link: link,
    on: on,
  );

  Future<BridgeApplied> write(BridgeMutation change) =>
      views.write(change, const []);

  Future<void> setCell(String row, String field, BridgeCell cell) => write(
    change(BridgeMutationKind.setCell, row: row, field: field, cell: cell),
  );

  Future<void> changeValues(
    String row,
    String field, {
    List<String> add = const [],
    List<String> remove = const [],
  }) => write(
    change(
      BridgeMutationKind.changeValues,
      row: row,
      field: field,
      cell: optionsValue(add),
      from: optionsValue(remove),
    ),
  );

  Future<void> open(BridgeRow row, {bool aside = false, bool write = false}) {
    if (!aside) views.state.leftFor(views.page, block, rowKey(row));
    return views.state.openRow(
      row.table ?? block,
      row.id,
      aside: aside,
      write: write,
    );
  }

  Future<void> linkHere(String row, List<BridgeFilter> filters) async {
    final here = views.state.rowPages[views.page]?.row;
    if (here == null) return;
    for (final filter in filters) {
      if (filter.matches != BridgeMatch.thisRow) continue;
      await write(
        change(
          BridgeMutationKind.linkRow,
          row: row,
          field: filter.field,
          link: here,
          on: true,
        ),
      );
    }
  }

  Future<String?> addRow(Map<String, BridgeCell> cells) async {
    final added = await write(change(BridgeMutationKind.addRow, last: true));
    for (final MapEntry(key: field, value: cell) in cells.entries) {
      await setCell(added.row!, field, cell);
    }
    return added.row;
  }
}

class TableData extends TableWriter {
  TableData(
    super.views,
    super.block, {
    required this.database,
    required this.numbers,
    required this.days,
  });

  final BridgeDatabase database;
  final NumberFormat numbers;
  final String days;

  late final dayFormat = shownDays(days);
  late final options = {
    for (final field in database.fields)
      for (final option in field.options) option.id: option,
  };

  String? get view => null;

  List<BridgeField> get cardable => database.fields;

  TableData of(BridgeRow row) => this;

  BridgeField? fieldIn(BridgeRow row, BridgeField column) => column;

  BridgeCell? valueIn(BridgeRow row, BridgeField column) =>
      switch (fieldIn(row, column)) {
        final field? => cellOf(row, field.id),
        null => null,
      };

  BridgeCell? groupIn(BridgeRow row, BridgeField column) =>
      valueIn(row, column);

  String? refusal(
    BridgeRow row,
    BridgeField column,
    BridgeCell group, {
    BridgeCell? from,
  }) => stays(row, column, group, from);

  String? stays(
    BridgeRow row,
    BridgeField column,
    BridgeCell group,
    BridgeCell? from,
  ) {
    if (group.kind != BridgeCellKind.empty ||
        !(fieldIn(row, column)?.several ?? false)) {
      return null;
    }
    final left = heldValues(groupIn(row, column))
        .where((value) => value != from?.text)
        .map((value) => column.options.byId(value)?.name)
        .firstOrNull;
    return left == null ? null : 'It also has “${titled(left)}”';
  }

  Future<void> regroup(
    BridgeRow row,
    BridgeField column,
    BridgeCell group, {
    BridgeCell? from,
  }) => column.several
      ? changeValues(
          row.id,
          column.id,
          add: heldValues(group),
          remove: heldValues(from),
        )
      : setCell(row.id, column.id, group);

  Map<String, BridgeOption> optionsIn(BridgeRow row, BridgeField column) =>
      of(row).options;

  Future<BridgeAnswer> read(BridgeQuery query) => views.state.read(query);

  Future<void> press(String row, String field) =>
      views.state.press(block, row, field);

  PendingSetup<BridgeCell?> cell(BridgeRow row, String field) => PendingSetup(
    views.state,
    'cell/$block/${row.id}/$field',
    cellOf(row, field),
    row,
  );

  Future<BridgeMutation> typedCell(
    String row,
    BridgeField field,
    BridgeCell cell,
  ) async {
    final typed =
        field.kind == BridgeFieldKind.text &&
            cell.kind == BridgeCellKind.text &&
            (cell.text ?? '').isNotEmpty
        ? firstValueKind(cell.text!, numbers, days)
        : null;
    final filled = typed == null
        ? null
        : await read(
            query(
              BridgeQueryKind.rows,
              block: block,
              limit: 0,
              filters: [
                BridgeFilter(field: field.id, matches: BridgeMatch.notEmpty),
              ],
            ),
          );
    final first = filled?.count == 0;
    return change(
      first ? BridgeMutationKind.setFirstCell : BridgeMutationKind.setCell,
      row: row,
      field: field.id,
      fieldKind: first ? typed!.kind : null,
      cell: first ? typed!.cell : cell,
    );
  }
}

String rowKey(BridgeRow row) =>
    row.table == null ? row.id : '${row.table}/${row.id}';

BridgeCell? cellOf(BridgeRow row, String field) {
  if (row.cells.where((cell) => cell.field == field).firstOrNull
      case final held?) {
    return held.value;
  }
  final computed = row.computed
      .where((value) => value.field == field)
      .firstOrNull;
  return switch (computed?.kind) {
    null || BridgeValueKind.blank => null,
    BridgeValueKind.number => numberValue(computed!.number),
    _ => textValue(BridgeCellKind.text, computed!.value),
  };
}

String rowTitle(BridgeRow row, BridgeDatabase database) {
  final first = database.fields.firstOrNull;
  final text = first == null ? null : cellOf(row, first.id)?.text;
  return titled(text);
}
