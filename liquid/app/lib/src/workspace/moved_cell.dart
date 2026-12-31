import 'package:intl/intl.dart';

import '../rust/api/chart.dart';
import '../rust/api/database.dart';
import 'cell_values.dart' show shownDays;
import 'lookup.dart';
import 'table_cells.dart';

String linkedTitle(BridgeLinkedRow row) => [
  ?row.shownId,
  if (row.name.isNotEmpty || row.shownId == null) titled(row.name),
].join(' ');

String movedText(
  BridgeField field,
  BridgeMovedCell moved,
  NumberFormat numbers,
  String days,
) {
  String held(BridgeCell cell) {
    final text = switch (cell.kind) {
      .links => cell.links.map(linkedTitle).join(', '),
      .checkbox => cell.checked ? 'checked' : 'not checked',
      .files => 'a file',
      .agent => cell.worker?.agent?.name ?? 'Thread',
      _ when field.kind == .checkbox => 'not checked',
      _ => cellPlainText(field, cell, numbers, shownDays(days)),
    };
    return text.isEmpty ? 'empty' : text;
  }

  return '${field.name}: ${held(moved.before)} → ${held(moved.after)}';
}
