import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../format.dart' show plural;
import '../owned_subtree.dart';
import '../rust/api/automation.dart';
import '../rust/api/database.dart';
import '../rust/api/moving.dart';
import 'automations.dart' show tableName;
import 'history_words.dart' show actorName;
import 'lookup.dart';
import 'move_rows.dart';
import 'row_agents.dart';
import 'workspace_state.dart';

const filesOverwrittenLater =
    'Files can no longer be opened from then on. Liquid overwrites their '
    'encrypted data in the background while this Workspace is open.';

typedef MovedLinks = ({String from, String Function(String table) named});

MovedLinks? movedLinks(WorkspaceState state, BridgeField field) =>
    switch (field.link) {
      final table? => (
        from: tableName(state, table),
        named: (table) => tableName(state, table),
      ),
      null => null,
    };

RowWork? workOn(
  RowAgents? agents, {
  List<BridgeWorker> workers = const [],
  String table = '',
  List<String> rows = const [],
}) => [
  for (final row in rows) agents?.of(table, row, null),
  for (final worker in workers) agents?.of('', '', worker),
].nonNulls.where((work) => work.busy).firstOrNull;

String workText(RowWork work) => switch (work) {
  RowWork(:final listed?) =>
    'The thread “${titled(listed.thread.title)}” on ${work.hostName} still '
        'works on this row. Move it once the thread has stopped.',
  _ =>
    '${work.agent?.name ?? 'An agent'} on ${work.hostName} is about to work '
        'on this row. Move it once the agent has stopped.',
};

Future<void> tellWork(BuildContext context, RowAgents agents, RowWork work) =>
    showOwnedDialog<void>(
      context: context,
      builder: (context) => ActionDialog(
        title: 'This row cannot move yet',
        dismiss: 'Close',
        actions: [
          if (work.worker case final worker?)
            PrimaryButton(
              label: 'Open thread',
              onPressed: () {
                Navigator.of(context).pop();
                unawaited(agents.openWorker(worker));
              },
            ),
        ],
        children: [Text(workText(work), style: DangerDialog.text(context))],
      ),
    );

String movedSinceText(WorkspaceState state, BridgeMovedSince since) {
  final by = switch (since.by) {
    final actor? => actorName(
      state,
      actor,
      state.rowAgents?.session.agents.list.value ?? const [],
    ),
    null => 'Someone',
  };
  final table = titled(since.table);
  final has = by == 'You' ? 'have' : 'has';
  return [
    'Undo is no longer possible.',
    switch (since.since) {
      .changed => '$by $has changed “${titled(since.what)}” in $table since.',
      .pageChanged => '$by $has changed the Page in $table since.',
      .deleted => '$by $has deleted the row in $table since.',
      .movedOn => '$by $has moved the row on to ${titled(since.what)} since.',
      .noWayBack => 'The row cannot return to where it was.',
    },
    if (since.back != null) 'Moving the row back keeps that change.',
  ].join(' ');
}

void offerMoveBack(
  BuildContext context,
  WorkspaceState state,
  BridgeMovedSince since,
) => state.notify?.call(
  .warning,
  movedSinceText(state, since),
  open: switch (since.back) {
    final back? => () {
      if (context.mounted) unawaited(moveBack(context, state, back));
    },
    null => null,
  },
  openLabel: 'Move back…',
);

Future<void> moveBack(
  BuildContext context,
  WorkspaceState state,
  BridgeMoveBack back,
) => moveRows(context, state, back.from, back.rows, to: back.to);

Future<String> staysBehindText(WorkspaceState state, String table) async {
  final left = await state.workspace.staysBehind(table: table);
  return [
    for (final BridgeStaysBehind(:rows, table: from) in left)
      if (from != null)
        ' ${plural(rows, 'row')} came from “${titled(from)}”. What '
            '${rows == 1 ? 'it' : 'they'} held there stays until you delete '
            'the earlier versions of “${titled(from)}”.'
      else
        ' ${plural(rows, 'row')} came from a deleted Table. What '
            '${rows == 1 ? 'it' : 'they'} held there stays until you delete '
            'that Table for good.',
  ].join();
}
