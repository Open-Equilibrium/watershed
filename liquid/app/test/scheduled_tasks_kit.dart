import 'package:liquid/src/rust/api/details.dart';
import 'package:liquid/src/rust/api/scheduled_tasks.dart';
import 'package:liquid/src/rust/api/session.dart';
import 'package:liquid/src/rust/third_party/meta_harness_core.dart';

BridgeScheduledTask scheduledTaskOf(
  String id,
  String title, {
  bool enabled = true,
  String? thread,
  String? failure,
  Delivery? delivery = .queue,
  BridgeRunStatus lastRun = .never,
  BridgeSchedule? schedule,
  String? policy,
  BridgeTaskSetup? setup,
  BridgeWebhookSettings? webhook,
}) => BridgeScheduledTask(
  automation: BridgeAutomation(
    id: id,
    createdAt: '$id was made',
    title: title,
    schedule: schedule ?? scheduleAt('07:30', const [1, 3]),
    enabled: enabled,
    lastRun: lastRun,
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
