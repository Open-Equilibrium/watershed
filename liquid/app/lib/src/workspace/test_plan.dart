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

class TestPlanSteps extends StatelessWidget {
  const TestPlanSteps(this.plan, {super.key});

  final BridgeTestPlan plan;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      spacing: WsMetrics.space2,
      children: [
        if (plan.failure case final failure?)
          WarningNotice('This run would stop and change nothing: $failure.'),
        for (final (index, step) in plan.steps.indexed)
          if (plan.failure == null || step.skipped != null)
            Row(
              crossAxisAlignment: CrossAxisAlignment.start,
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
                  child: Text(
                    [
                      'Step ${index + 1}, ${step.what}',
                      ?step.skipped ?? step.waits,
                    ].join(': '),
                    style: TextStyle(
                      color: step.skipped == null ? ws.text : ws.textMuted,
                    ),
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
