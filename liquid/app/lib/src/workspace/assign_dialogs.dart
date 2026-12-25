import 'package:flutter/material.dart';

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
import 'test_plan.dart';

String assignedTo(BridgeAssign to) => switch (to) {
  BridgeAssign(:final agent?) => '${agent.name} on ${to.hostName}',
  BridgeAssign(:final thread?) =>
    'a new thread in ${thread.project.isEmpty ? 'no project yet' : thread.project} '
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

Future<int?> askManyRows(BuildContext context, ManyRows many, String table) =>
    _askToAssign(
      context,
      titles: [for (final start in many.starts) start.title],
      name: many.starts.first.row!.name,
      to: many.starts.first.to,
      reached:
          'One change of yours reached ${plural(many.starts.length, 'row')} '
          'of $table.',
      standing: 'Nothing has started yet. Your change itself is saved.',
    );

Future<int?> askBeforeAssigning(
  BuildContext context,
  BridgeAgentsAsked asked,
  String table, {
  required bool changes,
}) => _askToAssign(
  context,
  titles: asked.titles,
  count: asked.rows.length,
  name: asked.name,
  to: asked.to,
  reached: 'This reaches ${plural(asked.rows.length, 'row')} of $table.',
  standing: changes
      ? 'Nothing is changed or started yet.'
      : 'Nothing has started yet.',
  without: changes,
);

Future<int?> _askToAssign(
  BuildContext context, {
  required List<String> titles,
  int? count,
  required String name,
  required BridgeAssign to,
  required String reached,
  required String standing,
  bool without = false,
}) => showOwnedDialog<int>(
  context: context,
  builder: (context) {
    final all = count ?? titles.length;
    void pick(int count) => Navigator.of(context).pop(count);
    final rest = all - 3;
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
        Text(
          '$reached “$name” would assign each to ${assignedTo(to)}. $standing',
          style: DangerDialog.text(context),
        ),
        Text(
          [
            for (final title in titles.take(3)) titled(title),
            if (rest > 0) 'and $rest more',
          ].join('\n'),
          style: compactStyle(context.ws.text),
        ),
      ],
    );
  },
);
