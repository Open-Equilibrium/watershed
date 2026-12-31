import 'dart:async';

import 'package:flutter/material.dart';

import '../format.dart';
import '../rust/api/cells.dart';
import '../rust/api/database.dart';
import '../rust/api/workspace.dart';
import 'lookup.dart';
import 'page_delete.dart' show askToDelete;
import 'row_picks.dart' show NowShown;
import 'table_data.dart';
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
        mutation(.removeRow, block: table.block, row: row.id, named: const []),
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
  await askToDelete<({BridgeRowPage? place, List<BridgeDependent> dependents})>(
    context,
    title: (read) => read == null
        ? 'Delete this row?'
        : 'Delete the row “${titled(read.place?.title)}”?',
    action: 'Delete row',
    what: 'the row',
    onError: (error) => state.report('Liquid did not delete this row: $error'),
    read: () async => (
      place: await state.rowPages.read(table, row),
      dependents: (await state.read(
        query(.tableDependents, block: table, row: row),
      )).dependents,
    ),
    asks: (read) => read.place != null && read.dependents.isNotEmpty,
    lines: (_) => ['Its Page goes with it.'],
    uses: (read) => read.dependents,
    delete: (read) async =>
        read.place == null ||
        await state.removeRow(read.place!, _tablesOf(read.dependents)),
  );
}

List<String> _tablesOf(List<BridgeDependent> dependents) => [
  for (final dependent in dependents) ?dependent.table,
];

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
  var deleted = false;
  Future<bool> delete(_Removable? read) async {
    try {
      final (rows, left, applied) = await state.inTurn('Deleting…', (
        write,
      ) async {
        final cells = read?.range ?? await range();
        final named = _tablesOf(read?.dependents ?? const []);
        final rows = {for (final row in cells.rows) (row.table, row.row)}
            .length;
        if (picked == null) {
          final applied = await write(
            (workspace) => workspace.removeRows(range: cells, named: named),
            (applied) => applied,
          );
          return (rows, 0, applied.action.isEmpty ? null : applied);
        }
        final done = await write(
          (workspace) => workspace.removePicked(
            named: named,
            table: picked.table,
            rows: [for (final row in cells.rows) row.row],
            shown: picked.shown(),
          ),
          (done) => done.applied,
        );
        return (rows - done.leftOut, done.leftOut, done.applied);
      });
      if (applied == null && rows > 0) return false;
      state.tellRows(
        (rows) => 'Deleted $rows',
        rows: rows,
        left: left,
        actions: [?applied?.action],
      );
      deleted = true;
    } on Object catch (error) {
      failed(error);
    }
    return true;
  }

  final overlay = Navigator.of(context, rootNavigator: true).overlay!;
  if (!reads && await delete(null) || !overlay.mounted) return deleted;
  await askToDelete<_Removable>(
    overlay.context,
    title: (_) => 'Delete $named?',
    action: 'Delete $named',
    what: 'the rows',
    onError: failed,
    read: () async {
      await state.settled;
      final cells = await range();
      return (
        range: cells,
        dependents: await state.workspace.rowsDependents(range: cells),
      );
    },
    asks: (read) => asks || read.dependents.isNotEmpty,
    lines: (_) => [?note],
    uses: (read) => read.dependents,
    delete: delete,
  );
  return deleted;
}
