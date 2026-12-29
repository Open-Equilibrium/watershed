import 'package:flutter/material.dart';

import '../after_build.dart';
import '../agent/permissions_menu.dart' show permissionsText;
import '../controls.dart';
import '../format.dart' show plural;
import '../owned_subtree.dart';
import '../rust/api/automation.dart';
import '../rust/api/several_rows.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'lookup.dart';
import 'row_agents.dart';
import 'shared_threads.dart';
import 'test_plan.dart';

String assignedTo(
  BridgeAssign to, {
  int threads = 1,
  bool perRow = false,
}) => switch (to) {
  BridgeAssign(:final agent?) => '${agent.name} on ${to.hostName}',
  BridgeAssign(:final thread?) =>
    '${threads == 1 ? 'a new thread' : '$threads new threads'}'
        '${perRow ? ' per row' : ''} in ${thread.project.isEmpty ? 'no project yet' : thread.project} '
        'on ${to.hostName} with ${thread.model.model} and '
        '${permissionsText(thread.permissions).$1} permissions',
  _ => 'nobody',
};

class const _MessageBox(final String message) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Container(
      constraints: const BoxConstraints(maxHeight: 320),
      padding: const .all(WsMetrics.space4),
      decoration: roundedBox(ws.subtle, border: ws.border),
      child: SingleChildScrollView(
        child: SelectableText(message, style: compactStyle(ws.text)),
      ),
    );
  }
}

Future<void> showAssignMessage(BuildContext context, BridgeTestMessage shown) =>
    showOwnedDialog<void>(
      context: context,
      builder: (context) => ActionDialog(
        title: 'What the agent gets for “${titled(shown.title)}”',
        actions: const [],
        children: [_MessageBox(shown.message)],
      ),
    );

enum AssignTest() {
  withAgent,
  withoutAgent,
}

Future<AssignTest?> askAssignTest(
  BuildContext context,
  BridgeTestMessage shown,
  BridgeAssign to, {
  required bool others,
  BridgeTestPlan? plan,
  String? notStarted,
}) => showOwnedDialog<AssignTest>(
  context: context,
  builder: (context) {
    void pick(AssignTest test) => Navigator.of(context).pop(test);
    return ActionDialog(
      title: testTitle(shown.title),
      actions: [
        PrimaryButton(
          label: 'Test without agent',
          onPressed: others ? () => pick(.withoutAgent) : null,
          disabledReason: 'This Automation has no other step.',
        ),
        SecondaryButton(
          label: 'Start agent',
          onPressed: notStarted == null ? () => pick(.withAgent) : null,
          disabledReason: notStarted,
        ),
      ],
      children: [
        Text(
          'This Automation starts an agent. “Test without agent” runs only '
          'its other steps, which you can revert in History. “Start agent” '
          'really assigns the row to ${assignedTo(to)}.',
          style: DangerDialog.text(context),
        ),
        if (plan != null) TestPlanSteps(plan),
        _MessageBox(shown.message),
      ],
    );
  },
);

typedef _AssignedBy = ({
  String name,
  BridgeAssign to,
  int threads,
  int rows,
  List<String> titles,
});

String _assigns(_AssignedBy by, {bool alone = false}) {
  final shared = by.to.thread?.together ?? false;
  return [
    if (!alone) plural(by.rows, 'row') else shared ? 'them' : 'each',
    if (shared && by.threads == 1) 'together',
    'to ${assignedTo(by.to, threads: shared ? by.threads : 1, perRow: !shared && !alone && by.rows > 1)}'
        '${shared ? ', up to ${mostRowsTogether()} rows in one thread' : ''}',
  ].join(' ');
}

List<_AssignedBy> _byAutomation(List<BridgeStart> starts) {
  final by = <String, List<BridgeStart>>{};
  for (final start in starts) {
    (by[start.row!.automation] ??= []).add(start);
  }
  return [
    for (final starts in by.values)
      (
        name: starts.first.row!.name,
        to: starts.first.to,
        threads: threadsOf(starts),
        rows: starts.length,
        titles: [for (final start in starts) start.title],
      ),
  ];
}

Future<int?> askManyRows(
  BuildContext context,
  ManyRows many,
  String Function(String table) nameOf,
) {
  final rows = <String, int>{};
  for (final start in many.starts) {
    final table = start.row!.table;
    rows[table] = (rows[table] ?? 0) + 1;
  }
  final reached = [
    for (final MapEntry(key: table, value: count) in rows.entries)
      '${plural(count, 'row')} of ${nameOf(table)}',
  ].join(' and ');
  return _askToAssign(
    context,
    by: _byAutomation(many.starts),
    reached: 'One change of yours reached $reached.',
    standing: 'Nothing has started yet. Your change itself is saved.',
  );
}

Future<int?> askBeforeAssigning(
  BuildContext context,
  BridgeAgentsAsked asked,
  String table, {
  required bool changes,
}) => _askToAssign(
  context,
  by: [
    for (final by in asked.by)
      (
        name: by.name,
        to: by.to,
        threads: threadsFor(by.to, by.rows),
        rows: by.rows,
        titles: [
          for (final start in asked.starts)
            if (start.automation == by.automation) ?start.title,
        ],
      ),
  ],
  reached: 'This reaches ${plural(asked.starts.length, 'row')} of $table.',
  standing: changes
      ? 'Nothing is changed or started yet.'
      : 'Nothing has started yet.',
  without: changes,
);

Future<int?> _askToAssign(
  BuildContext context, {
  required List<_AssignedBy> by,
  required String reached,
  required String standing,
  bool without = false,
}) => showOwnedDialog<int>(
  context: context,
  builder: (context) {
    final all = by.fold(0, (sum, by) => sum + by.rows);
    void pick(int count) => Navigator.of(context).pop(count);
    Widget body(String text) => Text(text, style: DangerDialog.text(context));
    Widget rows(_AssignedBy by) => Text(
      [
        for (final title in by.titles.take(3)) titled(title),
        if (by.rows > 3) 'and ${by.rows - 3} more',
      ].join('\n'),
      style: compactStyle(context.ws.text),
    );
    return ActionDialog(
      title: 'Assign ${plural(all, 'row')} at once?',
      actions: [
        if (all > RowAgents.askAbove) ...[
          PrimaryButton(
            label: 'Assign the first ${RowAgents.askAbove}',
            onPressed: () => pick(RowAgents.askAbove),
          ),
          SecondaryButton(label: 'Assign all $all', onPressed: () => pick(all)),
        ] else
          PrimaryButton(
            label: 'Assign ${plural(all, 'row')}',
            onPressed: () => pick(all),
          ),
        if (without)
          SecondaryButton(label: 'Assign none', onPressed: () => pick(0)),
      ],
      children: [
        if (by case [final only]) ...[
          body(
            '$reached “${only.name}” would assign '
            '${_assigns(only, alone: true)}. $standing',
          ),
          rows(only),
        ] else ...[
          body('$reached $standing'),
          for (final by in by) ...[
            body(
              '“${by.name}” would assign '
              '${_assigns(by)}.',
            ),
            rows(by),
          ],
        ],
      ],
    );
  },
);

Future<void> askStopTracking(
  BuildContext context,
  RowAgents agents,
  BridgeStart start,
) async {
  final stop = await showOwnedDialog<bool>(
    context: context,
    builder: (_) => _StopTracking(start),
  );
  if (stop == true) await agents.stopTracking(start);
}

class const _StopTracking(final BridgeStart start) extends StatefulWidget {
  @override
  State<_StopTracking> createState() => _StopTrackingState();
}

class _StopTrackingState() extends State<_StopTracking> {
  final _keep = FocusNode(debugLabel: 'Keep tracking');

  @override
  void initState() {
    super.initState();
    afterBuild(_keep.requestFocus);
  }

  @override
  void dispose() {
    _keep.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final host = widget.start.to.hostName;
    final muted = DangerDialog.text(context);
    return ActionDialog(
      title: 'Stop local tracking for “${titled(widget.start.title)}”?',
      width: 2 * WsMetrics.widthSide,
      cancelled: false,
      dismiss: 'Keep tracking',
      dismissFocus: _keep,
      primaryDismiss: true,
      actions: [
        SecondaryButton(
          label: 'Stop local tracking',
          color: context.ws.danger,
          focusable: true,
          onPressed: () => Navigator.of(context).pop(true),
        ),
      ],
      children: [
        Text(
          'The original pairing with $host was permanently removed. A new pairing can’t take over this job.',
          style: muted,
        ),
        Text(
          'The job may still be running on $host. Changes on that host may remain.',
          style: muted.copyWith(
            color: context.ws.warning,
            fontWeight: WsMetrics.fwMedium,
          ),
        ),
        Text(
          'Liquid will only stop tracking this job here. It won’t cancel the job or send it again.',
          style: muted,
        ),
      ],
    );
  }
}
