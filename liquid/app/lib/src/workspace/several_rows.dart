import 'package:flutter/material.dart';

import '../rust/api/replica.dart';
import '../rust/api/several_rows.dart';
import 'assign_dialogs.dart';
import 'automations.dart' show tableName;
import 'lookup.dart';
import 'row_agents.dart';
import 'row_picks.dart' show NowShown;
import 'workspace_state.dart';

Future<BridgeRowsDone?> _together(
  BuildContext context,
  WorkspaceState state,
  String table,
  Future<BridgeRowsDone> Function(
    LiquidWorkspace workspace,
    BridgeAgentsAnswer agents,
  )
  change, {
  required bool changes,
}) async {
  var agents = const BridgeAgentsAnswer(
    askAbove: RowAgents.askAbove,
    confirmed: 0,
  );
  await state.settled;
  while (true) {
    final done = await state.direct(
      (workspace) => change(workspace, agents),
      (done) => done.applied,
    );
    final asked = done.asked;
    if (asked == null) return done;
    if (!context.mounted) return null;
    final confirmed = await askBeforeAssigning(
      context,
      asked,
      tableName(state, table),
      changes: changes,
    );
    if (confirmed == null) return null;
    agents = BridgeAgentsAnswer(
      askAbove: RowAgents.askAbove,
      agreed: asked.starts,
      confirmed: confirmed,
    );
  }
}

Future<void> editRows(
  BuildContext context,
  WorkspaceState state,
  BridgeRowsEdit edit,
  NowShown shown, {
  required String Function(String rows) told,
}) async {
  try {
    final done = await _together(
      context,
      state,
      edit.table,
      (workspace, agents) =>
          workspace.editRows(edit: edit, shown: shown(), agents: agents),
      changes: true,
    );
    if (done == null) return;
    final rows = edit.rows.fold(0, (sum, change) => sum + change.rows.length);
    state.tellRows(
      told,
      rows: done.applied == null ? 0 : rows - done.leftOut,
      left: done.leftOut,
      actions: [?done.applied?.action],
    );
  } on Object catch (error) {
    state.report('Liquid did not change these rows: $error');
  }
}

Future<void> moveTogether(
  BuildContext context,
  WorkspaceState state,
  BridgeRowsMove moved,
  NowShown shown,
) async {
  final to = tableName(state, moved.to);
  try {
    final done = await _together(
      context,
      state,
      moved.to,
      (workspace, agents) =>
          workspace.movePicked(moved: moved, shown: shown(), agents: agents),
      changes: true,
    );
    if (done == null) return;
    state.tellRows(
      (rows) => moved.rows.length == 1 ? 'Moved to $to' : 'Moved $rows to $to',
      rows: moved.rows.length - done.leftOut,
      left: done.leftOut,
      actions: [?done.applied?.action],
    );
  } on Object catch (error) {
    state.report('Liquid moved nothing: $error');
  }
}

Future<void> pressRows(
  BuildContext context,
  WorkspaceState state,
  BridgeRowsPress press,
  NowShown shown, {
  required String button,
}) async {
  if (state.switchedOff(press.table, press.field) case final off?) {
    state.showAutomation?.call(off);
    return;
  }
  try {
    final done = await _together(
      context,
      state,
      press.table,
      (workspace, agents) =>
          workspace.pressRows(press: press, shown: shown(), agents: agents),
      changes: false,
    );
    if (done == null) return;
    state.ran(done.ran);
    final rows = done.ranOn.toInt();
    if (rows == 0 && done.leftOut == 0 && done.ran.isEmpty) {
      state.inform('“${titled(button)}” had nothing to run on these rows');
    }
    state.tellRows(
      (rows) => '“${titled(button)}” ran on $rows',
      rows: rows,
      left: done.leftOut,
      actions: [for (final run in done.ran) ?run.action],
    );
  } on Object catch (error) {
    state.report('Liquid did not run this button: $error');
  }
}
