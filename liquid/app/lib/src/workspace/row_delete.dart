import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../rust/api/database.dart';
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
          .write(table.change(BridgeMutationKind.removeRow, row: row.id))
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
    query(BridgeQueryKind.tableDependents, block: table, row: row),
  )).dependents,
);
