import 'package:intl/intl.dart';

import '../rust/api/calculation.dart';
import '../rust/api/database.dart';
import '../rust/api/workspace.dart';
import 'cell_pickers.dart';
import 'explorer.dart' show untitled;
import 'workspace_state.dart';

class TableData {
  TableData({
    required this.page,
    required this.block,
    required this.database,
    required this.read,
    required this.write,
    required this.press,
    required this.numbers,
    required this.days,
  });

  final String page;
  final String block;
  final BridgeDatabase database;
  final Future<BridgeAnswer> Function(BridgeQuery query) read;
  final Future<BridgeApplied> Function(BridgeMutation change) write;
  final Future<void> Function(String row, String field) press;
  final NumberFormat numbers;
  final String days;

  late final dayFormat = shownDays(days);
  late final options = {
    for (final field in database.fields)
      for (final option in field.options) option.id: option,
  };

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
    String? link,
  }) => mutation(
    kind,
    page: page,
    block: block,
    row: row,
    field: field,
    cell: cell,
    text: text,
    after: after,
    last: last,
    color: color,
    fieldKind: fieldKind,
    link: link,
  );

  Future<void> setCell(String row, String field, BridgeCell cell) => write(
    change(BridgeMutationKind.setCell, row: row, field: field, cell: cell),
  );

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

  Future<String?> addRow(Map<String, BridgeCell> cells) async {
    final added = await write(change(BridgeMutationKind.addRow, last: true));
    for (final MapEntry(key: field, value: cell) in cells.entries) {
      await setCell(added.row!, field, cell);
    }
    return added.row;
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
    BridgeValueKind.number => BridgeCell(
      links: const [],
      kind: BridgeCellKind.number,
      number: computed!.number,
      checked: false,
      files: const [],
    ),
    _ => textValue(BridgeCellKind.text, computed!.value),
  };
}

String rowTitle(BridgeRow row, BridgeDatabase database) {
  final first = database.fields.firstOrNull;
  final text = first == null ? null : cellOf(row, first.id)?.text;
  return text == null || text.isEmpty ? untitled : text;
}

const emptyValue = BridgeCell(
  links: [],
  kind: BridgeCellKind.empty,
  number: 0,
  checked: false,
  files: [],
);

BridgeCell textValue(BridgeCellKind kind, String text) => BridgeCell(
  links: const [],
  kind: kind,
  text: text,
  number: 0,
  checked: false,
  files: const [],
);
