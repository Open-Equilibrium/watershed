import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../format.dart';
import '../rust/api/cells.dart';
import '../rust/api/database.dart';
import '../rust/api/workspace.dart';
import 'lookup.dart';
import 'row_picks.dart' show NowShown;
import 'table_data.dart';
import 'table_view_parts.dart';
import 'workspace_state.dart';

Future<void> deleteRow(
  BuildContext context,
  TableWriter table,
  BridgeRow row,
) async {
  final overlay = Navigator.of(context, rootNavigator: true).overlay!;
  if (!row.page) {
    try {
      final result = await table.write(
        mutation(
          .removeRow,
          block: table.block,
          row: row.id,
          dependents: const [],
        ),
      );
      if (result.action.isNotEmpty) return;
    } on Object {
      return;
    }
  }
  if (!overlay.mounted) return;
  await deleteRowWithPage(
    overlay.context,
    table.views.state,
    table.block,
    row.id,
  );
}

Future<void> deleteRowWithPage(
  BuildContext context,
  WorkspaceState state,
  String table,
  String row,
) async {
  final overlay = Navigator.of(context, rootNavigator: true).overlay!;
  var changed = false;
  while (true) {
    if (!overlay.mounted) return;
    final load = _reading(state, table, row);
    final confirmed = await showDialog<bool>(
      context: overlay.context,
      builder: (_) => LoadedDialog(
        onError: (error) =>
            state.report('Liquid did not delete this row: $error'),
        title: 'Delete this row?',
        load: load,
        settle: (read) =>
            read.place != null && (changed || read.dependents.isNotEmpty)
            ? null
            : true,
        builder: (context, read) => DangerDialog(
          title: 'Delete the row “${titled(read.place?.title)}”?',
          action: 'Delete row',
          children: [
            Text('Its Page goes with it.', style: DangerDialog.text(context)),
            if (read.dependents.isNotEmpty)
              DependentsList(read.dependents, deleting: 'the row'),
          ],
        ),
      ),
    );
    if (confirmed != true) return;
    final read = await load;
    if (read.place == null ||
        await state.removeRow(read.place!, read.dependents)) {
      return;
    }
    changed = true;
  }
}

Future<({BridgeRowPage? place, List<BridgeDependent> dependents})> _reading(
  WorkspaceState state,
  String table,
  String row,
) async => (
  place: await state.rowPages.read(table, row),
  dependents: (await state.read(
    query(.tableDependents, block: table, row: row),
  )).dependents,
);

typedef _Removable = ({
  BridgeCellRange range,
  List<BridgeDependent> dependents,
});

Future<bool> deleteRows(
  BuildContext context,
  WorkspaceState state,
  String table,
  List<String> rows, {
  required int pages,
  required NowShown shown,
}) => removeRows(
  context,
  state,
  picked: (table: table, shown: shown),
  count: rows.length,
  asks: pages > 0,
  reads: true,
  note: switch (pages) {
    0 => null,
    1 when rows.length == 1 => 'Its Page goes with it.',
    1 => '1 of them has a Page, which goes with it.',
    _ => '$pages of them have a Page, which goes with them.',
  },
  range: () async => BridgeCellRange(
    tables: [BridgeRangeTable(table: table, fields: const [])],
    rows: [for (final row in rows) BridgeRangeRow(table: 0, row: row)],
  ),
);

Future<bool> removeRows(
  BuildContext context,
  WorkspaceState state, {
  required int count,
  required bool asks,
  required bool reads,
  required String? note,
  required Future<BridgeCellRange> Function() range,
  ({String table, NowShown shown})? picked,
}) async {
  final named = counted(count, 'row');
  void failed(Object error) =>
      state.report('Liquid did not delete the rows: $error');
  Future<_Removable> read() async {
    await state.settled;
    final cells = await range();
    return (
      range: cells,
      dependents: await state.workspace.rowsDependents(range: cells),
    );
  }

  final overlay = Navigator.of(context, rootNavigator: true).overlay!;
  final load = reads ? read() : null;
  if (load != null) {
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (_) => LoadedDialog(
        title: 'Delete $named?',
        load: load,
        onError: failed,
        settle: (read) => asks || read.dependents.isNotEmpty ? null : true,
        builder: (context, read) => DangerDialog(
          title: 'Delete $named?',
          action: 'Delete $named',
          children: [
            if (note != null) Text(note, style: DangerDialog.text(context)),
            if (read.dependents.isNotEmpty)
              DependentsList(read.dependents, deleting: 'the rows'),
          ],
        ),
      ),
    );
    if (!(confirmed ?? false)) return false;
  }
  try {
    final (rows, left, applied) = await state.inTurn('Deleting…', (
      write,
    ) async {
      final read = await load;
      final cells = read?.range ?? await range();
      final expected = read?.dependents ?? const <BridgeDependent>[];
      final rows = {for (final row in cells.rows) (row.table, row.row)}.length;
      if (picked == null) {
        final applied = await write(
          (workspace) => workspace.removeRows(range: cells, expected: expected),
          (applied) => applied,
        );
        return (rows, 0, applied);
      }
      final done = await write(
        (workspace) => workspace.removePicked(
          expected: expected,
          table: picked.table,
          rows: [for (final row in cells.rows) row.row],
          shown: picked.shown(),
        ),
        (done) => done.applied,
      );
      return (rows - done.leftOut, done.leftOut, done.applied);
    });
    state.tellRows(
      (rows) => 'Deleted $rows',
      rows: rows,
      left: left,
      actions: [?applied?.action],
    );
    return true;
  } on Object catch (error) {
    if (error.toString() == 'The uses of these rows changed.' &&
        overlay.mounted) {
      return removeRows(
        overlay.context,
        state,
        count: count,
        asks: true,
        reads: true,
        note: note,
        range: range,
        picked: picked,
      );
    }
    failed(error);
    return false;
  }
}
