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
) => deleteRows(context, table.views.state, table.block, [
  row.id,
], pages: row.page ? 1 : 0);

typedef _Removable = ({
  BridgeCellRange range,
  BridgeRowPage? place,
  List<BridgeDependent> dependents,
});

Future<bool> deleteRows(
  BuildContext context,
  WorkspaceState state,
  String table,
  List<String> rows, {
  required int pages,
  NowShown? shown,
}) => removeRows(
  context,
  state,
  picked: shown == null ? null : (table: table, shown: shown),
  single: shown == null && rows.length == 1,
  count: rows.length,
  asks: shown != null && pages > 0,
  reads: shown != null || pages > 0,
  note: switch (pages) {
    _ when rows.length == 1 && (shown == null || pages > 0) =>
      'Its Page goes with it.',
    0 => null,
    1 => '1 of them has a Page, which goes with it.',
    _ => '$pages of them have a Page, which goes with them.',
  },
  range: () async => _rows(table, rows),
);

BridgeCellRange _rows(String table, List<String> rows) => BridgeCellRange(
  tables: [BridgeRangeTable(table: table, fields: const [])],
  rows: [for (final row in rows) BridgeRangeRow(table: 0, row: row)],
);

Future<bool> removeRows(
  BuildContext context,
  WorkspaceState state, {
  bool single = false,
  required int count,
  required bool asks,
  required bool reads,
  required String? note,
  required Future<BridgeCellRange> Function() range,
  ({String table, NowShown shown})? picked,
}) async {
  final named = counted(count, 'row');
  final what = single ? 'the row' : 'the rows';
  void failed(Object error) => state.report(
    "Liquid did not delete ${single ? 'this row' : what}: $error",
  );
  var deleted = false;
  Future<bool> delete(_Removable? read) async {
    if (single && read != null && read.place == null) return true;
    try {
      final (rows, left, applied) = await state.inTurn('Deleting…', (
        write,
      ) async {
        final cells = read?.range ?? await range();
        final named = [
          for (final dep in read?.dependents ?? const <BridgeDependent>[])
            ?dep.table,
        ];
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
      }, cancel: state.workspace.stopChange);
      if (applied == null && rows > 0) return false;
      if (read?.place case final place?) {
        state.deletedRow(place, applied!);
      } else if (!single) {
        state.tellRows(
          (rows) => 'Deleted $rows',
          rows: rows,
          left: left,
          actions: [?applied?.action],
        );
      }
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
    title: (read) => !single
        ? 'Delete $named?'
        : read == null
        ? 'Delete this row?'
        : 'Delete the row “${titled(read.place?.title)}”?',
    action: single ? 'Delete row' : 'Delete $named',
    what: what,
    onError: failed,
    read: () async {
      await state.settled;
      var cells = await range();
      final place = single
          ? await state.rowPages.read(
              cells.tables.single.table,
              cells.rows.single.row,
            )
          : null;
      if (place != null) cells = _rows(place.table, [place.row]);
      return (
        range: cells,
        place: place,
        dependents: single && place == null
            ? const <BridgeDependent>[]
            : await state.workspace.rowsDependents(range: cells),
      );
    },
    asks: (read) => asks || read.dependents.isNotEmpty,
    lines: (_) => [?note],
    uses: (read) => read.dependents,
    delete: delete,
  );
  return deleted;
}
