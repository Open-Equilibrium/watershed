import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/automations_dialog.dart';
import 'package:liquid/src/rust/api/details.dart';
import 'package:liquid/src/rust/api/scheduled_tasks.dart';
import 'package:liquid/src/rust/api/session.dart';
import 'package:liquid/src/rust/third_party/meta_harness_core.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'focus_kit.dart';

Future<void> pumpAutomations(
  WidgetTester tester,
  SessionState? state, {
  WorkspaceState? workspace,
  VoidCallback? onClose,
  Size size = const Size(1100, 900),
}) async {
  await pumpApp(
    tester,
    Scaffold(
      body: AutomationsDialog(
        workspace: workspace,
        state: state,
        onHosts: () {},
        onClose: onClose ?? () {},
      ),
    ),
    size: size,
  );
  await tester.pumpAndSettle();
}

Finder switchOf(String automation) => find.descendant(
  of: find.bySemanticsLabel(automation),
  matching: find.byType(Switch),
);

Future<void> actOn(WidgetTester tester, String automation, String act) async {
  await tap(tester, find.bySemanticsLabel('Actions for $automation'));
  await tap(tester, find.text(act).last);
}

BridgeScheduledTask scheduledTaskOf(
  String id,
  String title, {
  bool enabled = true,
  String? thread,
  String? failure,
  Delivery? delivery = .queue,
  BridgeRunStatus lastRun = .never,
  int? lastRunMs,
  BridgeSchedule? schedule,
  String? policy,
  BridgeTaskSetup? setup,
  WebhookSettings? webhook,
}) => BridgeScheduledTask(
  automation: BridgeAutomation(
    id: id,
    createdAt: '$id was made',
    title: title,
    schedule: schedule ?? scheduleAt('07:30', const [1, 3]),
    enabled: enabled,
    lastRun: lastRun,
    lastRunMs: lastRunMs,
    delivery: delivery,
    blockedByPolicy: policy,
  ),
  prompt: 'Read the feeds of $title.',
  thread: thread,
  failure: failure,
  setup: setup,
  webhook: webhook,
);

BridgeSchedule scheduleAt(String time, List<int> days) =>
    BridgeSchedule(kind: .fixedTime, timeOfDay: time, weekdays: days);

extension MadeAgain on BridgeAutomation {
  BridgeAutomation copyMade(String createdAt) => BridgeAutomation(
    id: id,
    createdAt: createdAt,
    title: title,
    schedule: schedule,
    enabled: enabled,
    lastRun: lastRun,
    delivery: delivery,
  );
}

BridgeTaskSetup setupOf(BridgePermissions permissions) => BridgeTaskSetup(
  project: 'acme',
  destination: .continue_,
  workspace: const BridgeTaskWorkspace(fromOrigin: false),
  model: const BridgeModelChoice(
    instance: 'codex',
    model: 'gpt-6.1',
    optionIds: [],
    values: [],
  ),
  permissions: permissions,
);
