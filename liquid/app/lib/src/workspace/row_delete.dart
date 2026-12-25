import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../format.dart';
import '../rust/api/cells.dart';
import '../rust/api/database.dart';
import '../rust/api/several_rows.dart';
import '../rust/api/workspace.dart';
import 'lookup.dart';
import 'table_data.dart';
import 'table_view_parts.dart';
import 'workspace_state.dart';

Future<void> deleteRow(
  BuildContext context,
  TableWriter table,
  BridgeRow row,
) => row.page
    ? deleteRowWithPage(context, table.views.state, table.block, row.id)
    : table
          .write(table.change(.removeRow, row: row.id))
          .then<void>((_) {}, onError: (Object _) {});

Future<void> deleteRowWithPage(
  BuildContext context,
  WorkspaceState state,
  String table,
  String row,
) async {
  final load = _reading(state, table, row);
  final confirmed = await showDialog<bool>(
    context: context,
    builder: (_) => LoadedDialog(
      onError: (error) =>
          state.report('Liquid did not delete this row: $error'),
      title: 'Delete this row?',
      load: load,
      settle: (read) =>
          read.place != null && read.dependents.isNotEmpty ? null : true,
      builder: (context, read) => DangerDialog(
        title: 'Delete the row “${titled(read.place?.title)}”?',
        action: 'Delete row',
        children: [
          Text('Its Page goes with it.', style: DangerDialog.text(context)),
          DependentsList(read.dependents, deleting: 'the row'),
        ],
      ),
    ),
  );
  if (confirmed != true) return;
  if ((await load).place case final place?) await state.removeRow(place);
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
  required BridgeRowsShown shown,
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
  ({String table, BridgeRowsShown shown})? picked,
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
      final cells = (await load)?.range ?? await range();
      final rows = {for (final row in cells.rows) (row.table, row.row)}.length;
      if (picked == null) {
        final applied = await write(
          (workspace) => workspace.removeRows(range: cells),
          (applied) => applied,
        );
        return (rows, 0, applied);
      }
      final done = await write(
        (workspace) => workspace.removePicked(
          table: picked.table,
          rows: [for (final row in cells.rows) row.row],
          shown: picked.shown,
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
    failed(error);
    return false;
  }
}
