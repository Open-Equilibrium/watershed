import 'dart:async';

import 'package:flutter/material.dart';

import '../format.dart';
import '../rust/api/automation.dart';
import '../rust/api/several_rows.dart';
import 'assign_dialogs.dart';
import 'automations.dart' show tableName;
import 'lookup.dart';
import 'row_agents.dart';
import 'workspace_state.dart';

Future<List<BridgeAgentsAgreed>?> _agreed(
  BuildContext context,
  WorkspaceState state,
  String table,
  List<BridgeAgentsAsked> asked, {
  required bool changes,
}) async {
  final agreed = <BridgeAgentsAgreed>[];
  for (final question in asked) {
    if (question.rows.length <= RowAgents.askAbove) continue;
    if (!context.mounted) return null;
    final confirmed = await askBeforeAssigning(
      context,
      question,
      tableName(state, table),
      changes: changes,
    );
    if (confirmed == null) return null;
    agreed.add(
      BridgeAgentsAgreed(
        automation: question.automation,
        rows: question.rows,
        confirmed: confirmed,
      ),
    );
  }
  return agreed;
}

Future<bool> editRows(
  BuildContext context,
  WorkspaceState state,
  BridgeRowsEdit edit, {
  required String told,
}) async {
  try {
    await state.settled;
    final asked = await state.workspace.agentsForEdit(edit: edit);
    if (!context.mounted) return false;
    final agreed = await _agreed(
      context,
      state,
      edit.table,
      asked,
      changes: true,
    );
    if (agreed == null) return false;
    final applied = await state.direct(
      (workspace) => workspace.editRows(edit: edit, agreed: agreed),
      (applied) => applied,
    );
    state.inform(
      told,
      undo: () => unawaited(state.revertChanges([applied.action])),
    );
    return true;
  } on Object catch (error) {
    state.report('Liquid did not change these rows: $error');
    return false;
  }
}

Future<bool> pressRows(
  BuildContext context,
  WorkspaceState state,
  BridgeRowsPress press, {
  required String button,
}) async {
  if (state.switchedOff(press.table, press.field) case final off?) {
    state.showAutomation?.call(off);
    return false;
  }
  try {
    await state.settled;
    final asked = await state.workspace.agentsForPress(press: press);
    if (!context.mounted) return false;
    final agreed = await _agreed(
      context,
      state,
      press.table,
      asked,
      changes: false,
    );
    if (agreed == null) return false;
    var ran = const <BridgeRan>[];
    await state.direct((workspace) async {
      ran = await workspace.pressRows(press: press, agreed: agreed);
    }, (_) => null);
    state.ran(ran);
    final actions = [for (final run in ran) ?run.action];
    final failed = ran.where((run) => run.failure != null).length;
    final done = press.rows.length - failed;
    if (done > 0) {
      state.inform(
        '“${titled(button)}” ran on ${counted(done, 'row')}',
        undo: actions.isEmpty
            ? null
            : () => unawaited(state.revertChanges(actions)),
      );
    }
    return true;
  } on Object catch (error) {
    state.report('Liquid did not run this button: $error');
    return false;
  }
}
