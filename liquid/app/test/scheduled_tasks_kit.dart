import 'package:flutter_rust_bridge/flutter_rust_bridge_for_generated.dart'
    show Int64List;
import 'package:liquid/src/rust/api/details.dart';
import 'package:liquid/src/rust/api/scheduled_tasks.dart';

BridgeScheduledTask scheduledTaskOf(
  String id,
  String title, {
  bool enabled = true,
  String? thread,
  String? failure,
  BridgeDelivery? delivery = BridgeDelivery.queue,
  BridgeRunStatus lastRun = BridgeRunStatus.never,
  BridgeSchedule? schedule,
  String? policy,
  BridgeTaskSetup? setup,
  BridgeWebhookSettings? webhook,
}) => BridgeScheduledTask(
  automation: BridgeAutomation(
    id: id,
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

BridgeSchedule scheduleAt(String time, List<int> days) => BridgeSchedule(
  kind: BridgeScheduleKind.fixedTime,
  timeOfDay: time,
  weekdays: Int64List.fromList(days),
);
