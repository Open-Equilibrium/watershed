import 'package:flutter/material.dart';

import '../agent/permissions_menu.dart' show permissionsText;
import '../controls.dart';
import '../format.dart' show plural;
import '../owned_subtree.dart';
import '../rust/api/automation.dart';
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

class _MessageBox extends StatelessWidget {
  const _MessageBox(this.message);

  final String message;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Container(
      constraints: const BoxConstraints(maxHeight: 320),
      padding: const EdgeInsets.all(WsMetrics.space4),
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

enum AssignTest { withAgent, withoutAgent }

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
          onPressed: others ? () => pick(AssignTest.withoutAgent) : null,
          disabledReason: 'This Automation has no other step.',
        ),
        SecondaryButton(
          label: 'Start agent',
          onPressed: notStarted == null
              ? () => pick(AssignTest.withAgent)
              : null,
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
    showOwnedDialog<int>(
      context: context,
      builder: (context) {
        final count = many.starts.length;
        final first = many.starts.first;
        void pick(int count) => Navigator.of(context).pop(count);
        final rest = count - 3;
        return ActionDialog(
          title: 'Assign ${plural(count, 'row')} at once?',
          actions: count > RowAgents.askAbove
              ? [
                  PrimaryButton(
                    label: 'Assign the first ${RowAgents.askAbove}',
                    onPressed: () => pick(RowAgents.askAbove),
                  ),
                  SecondaryButton(
                    label: 'Assign all $count',
                    onPressed: () => pick(count),
                  ),
                ]
              : [
                  PrimaryButton(
                    label: 'Assign ${plural(count, 'row')}',
                    onPressed: () => pick(count),
                  ),
                ],
          children: [
            Text(
              'One change of yours reached ${plural(count, 'row')} of $table. '
              '“${first.name}” would assign each to ${assignedTo(first.to)}. '
              'Nothing has started yet. Your change itself is saved.',
              style: DangerDialog.text(context),
            ),
            Text(
              [
                for (final start in many.starts.take(3)) titled(start.title),
                if (rest > 0) 'and $rest more',
              ].join('\n'),
              style: compactStyle(context.ws.text),
            ),
          ],
        );
      },
    );
