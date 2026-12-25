import 'package:flutter/material.dart';

import '../controls.dart';
import '../owned_subtree.dart';
import '../rust/api/automation.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'lookup.dart';

String skippedSteps(int count) =>
    'skipped $count ${count == 1 ? 'step' : 'steps'}';

String testTitle(String row) => 'Test with “${titled(row)}”?';

class const TestPlanSteps(final BridgeTestPlan plan, {super.key})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Column(
      crossAxisAlignment: .stretch,
      spacing: WsMetrics.space2,
      children: [
        if (plan.failure case final failure?)
          WarningNotice('This run would stop and change nothing: $failure.'),
        for (final (index, step) in plan.steps.indexed)
          if (plan.failure == null || step.skipped != null)
            Row(
              crossAxisAlignment: .start,
              spacing: WsMetrics.space3,
              children: [
                SizedBox(
                  width: 64,
                  child: Text(
                    step.skipped != null
                        ? 'Skipped'
                        : step.waits != null
                        ? 'Then'
                        : 'Runs',
                    style: TextStyle(
                      color: step.skipped == null ? ws.text : ws.textMuted,
                      fontWeight: WsMetrics.fwMedium,
                    ),
                  ),
                ),
                Expanded(
                  child: Column(
                    crossAxisAlignment: .start,
                    children: [
                      Text(
                        [
                          'Step ${index + 1}, ${step.what}',
                          ?step.skipped ?? step.waits,
                        ].join(': '),
                        style: TextStyle(
                          color: step.skipped == null ? ws.text : ws.textMuted,
                        ),
                      ),
                      for (final row in [
                        for (final row in step.rows) titled(row),
                        if (step.more > 0) 'and ${step.more} more',
                      ])
                        Text(row, style: TextStyle(color: ws.textMuted)),
                    ],
                  ),
                ),
              ],
            ),
      ],
    );
  }
}

Future<bool> askTest(BuildContext context, BridgeTestPlan plan) async =>
    await showOwnedDialog<bool>(
      context: context,
      builder: (context) => ActionDialog(
        title: testTitle(plan.title),
        actions: [
          PrimaryButton(
            label: 'Run',
            onPressed: plan.failure == null
                ? () => Navigator.of(context).pop(true)
                : null,
            disabledReason: 'This run would stop.',
          ),
        ],
        children: [
          Text(
            'This really runs the steps on the row. You can revert it in '
            'History.',
            style: DangerDialog.text(context),
          ),
          TestPlanSteps(plan),
        ],
      ),
    ) ??
    false;
