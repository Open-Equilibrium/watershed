import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/card_automations.dart';
import 'package:liquid/src/format.dart';
import 'package:liquid/src/rust/api/details.dart';
import 'package:liquid/src/rust/third_party/meta_harness_core.dart';

import 'card_harness.dart';
import 'fake_backend.dart';

BridgeSchedule scheduleOf(
  ScheduleKind kind, {
  String? timeOfDay,
  int? everyMs,
  String? runAt,
  List<int> weekdays = const [],
}) => BridgeSchedule(
  kind: kind,
  timeOfDay: timeOfDay,
  everyMs: everyMs,
  runAt: runAt,
  weekdays: weekdays,
);

BridgeSchedule daily(String time, {List<int> weekdays = const []}) =>
    scheduleOf(.fixedTime, timeOfDay: time, weekdays: weekdays);

BridgeAutomation taskOf({
  String id = 'a1',
  String title = 'Nightly check',
  BridgeRunStatus lastRun = .never,
  int? nextRunMs,
  BridgeSchedule? schedule,
  Delivery? delivery,
}) => BridgeAutomation(
  id: id,
  createdAt: '$id was made',
  title: title,
  schedule: schedule ?? daily('09:30'),
  enabled: true,
  nextRunMs: nextRunMs,
  lastRun: lastRun,
  delivery: delivery,
);

void main() {
  test('one-time schedules that differ never look the same', () {
    Duration berlin(DateTime at) =>
        Duration(hours: at.isBefore(DateTime.utc(2030, 10, 27, 1)) ? 2 : 1);
    for (final (asked, shown) in const [
      ('2030-10-26T07:00:00.000Z', 'Oct 26, 2030, 09:00'),
      ('2030-10-26T07:00:01Z', 'Oct 26, 2030, 09:00:01'),
      ('2030-10-26T07:00:59.1234567890Z', '2030-10-26T07:00:59.1234567890Z'),
      ('2030-10-26T07:00:00.000000500Z', 'Oct 26, 2030, 09:00:00.0000005'),
      ('2030-10-27T02:30:00+02:00', 'Oct 27, 2030, 02:30 UTC+02:00'),
      ('2030-10-27T02:30:00+01:00', 'Oct 27, 2030, 02:30 UTC+01:00'),
      ('2030-10-27T04:30:00+01:00', 'Oct 27, 2030, 04:30'),
      ('2030-10-26T07:00:60Z', '2030-10-26T07:00:60Z'),
      ('tomorrow', 'tomorrow'),
    ]) {
      expect(onceLabel(asked, berlin), shown);
    }
    clockIs24Hour = false;
    addTearDown(() => clockIs24Hour = true);
    expect(
      onceLabel('2030-10-26T07:00:01Z', berlin),
      'Oct 26, 2030, 9:00:01 AM',
    );
  });

  testWidgets('a task shows its next run and runs or pauses', (tester) async {
    final session = FakeSession()
      ..automationList = [
        taskOf(
          nextRunMs: DateTime.now()
              .add(const Duration(days: 3))
              .millisecondsSinceEpoch,
        ),
      ];
    await pumpCard(tester, session: session);
    expect(find.text('Automations'), findsOneWidget);
    expect(find.text('Only routines managed by Liquid'), findsOneWidget);
    expect(find.text('Nightly check'), findsOneWidget);
    expect(find.text('Daily at 09:30 · next in 3d'), findsOneWidget);

    expect(find.bySemanticsLabel('Run Nightly check now'), findsOneWidget);
    await tester.tap(find.byTooltip('Run now'));
    await tester.pumpAndSettle();
    expect(session.calls, contains('run automation a1 a1 was made'));

    await tester.tap(find.byType(Switch));
    await tester.pumpAndSettle();
    expect(session.calls, contains('automation a1 a1 was made enabled=false'));
  });

  testWidgets('a task says it is queued and how its message is delivered', (
    tester,
  ) async {
    final session = FakeSession()
      ..automationList = [
        taskOf(lastRun: .queued, delivery: .queue),
        taskOf(id: 'a2', title: 'Set up by T3'),
      ];
    await pumpCard(tester, session: session);
    expect(find.text('Queued'), findsOneWidget);
    await tester.tap(find.byTooltip('Delivery'));
    await tester.pumpAndSettle();
    expect(
      find.text(
        'Waits for the current turn to finish, then starts a new turn.',
      ),
      findsOneWidget,
    );
    await tester.tap(find.text('Queue'));
    await tester.pumpAndSettle();
    expect(session.calls.where((call) => call.contains('delivery')), isEmpty);
    await tester.tap(find.byTooltip('Delivery'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Steer or start'));
    await tester.pumpAndSettle();
    expect(
      session.calls,
      contains('automation a1 a1 was made delivery=steerOrStart'),
    );
  });

  testWidgets('a long automation list that shrinks regains full density', (
    tester,
  ) async {
    await tester.binding.setSurfaceSize(const Size(800, 1400));
    final state = await pumpCard(
      tester,
      session: FakeSession()
        ..automationList = [
          for (var index = 0; index < 30; index++)
            taskOf(id: 'a$index', title: 'Task $index'),
        ],
      height: 700,
    );
    expect(find.text('Automations'), findsNothing, reason: 'too long: compact');

    state.thread.automations.value = [taskOf()];
    await tester.pumpAndSettle();
    expect(find.text('Automations'), findsOneWidget);
  });
}
