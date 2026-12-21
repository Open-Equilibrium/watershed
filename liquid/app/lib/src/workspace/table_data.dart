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

  BridgeMutation change(
    BridgeMutationKind kind, {
    String? row,
    String? field,
    BridgeCell? cell,
    String? text,
    String? after,
    bool last = false,
    int color = 0,
    BridgeFieldKind? fieldKind,
    BridgeNumberFormat? format,
    String? option,
    String? link,
  }) => mutation(
    kind,
    page: views.page,
    block: block,
    row: row,
    field: field,
    cell: cell,
    text: text,
    after: after,
    last: last,
    color: color,
    fieldKind: fieldKind,
    format: format,
    option: option,
    link: link,
  );

  Future<BridgeApplied> write(BridgeMutation change) =>
      views.write(change, const []);

  Future<void> setCell(String row, String field, BridgeCell cell) => write(
    change(BridgeMutationKind.setCell, row: row, field: field, cell: cell),
  );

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

  Future<BridgeAnswer> read(BridgeQuery query) => views.state.read(query);

  Future<void> press(String row, String field) =>
      views.state.press(block, row, field);

  PendingSetup<BridgeCell?> cell(String row, String field) =>
      views.state.pending('cell/$block/$row/$field');

  BridgeCell? held(BridgeRow row, String field) =>
      cell(row.id, field).value(cellOf(row, field), from: row);

  Future<BridgeApplied> typeCell(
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
    return filled != null && filled.count == 0
        ? write(
            change(
              BridgeMutationKind.setFirstCell,
              row: row,
              field: field.id,
              fieldKind: typed!.kind,
              cell: typed.cell,
            ),
          )
        : write(
            change(
              BridgeMutationKind.setCell,
              row: row,
              field: field.id,
              cell: cell,
            ),
          );
  }
}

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
