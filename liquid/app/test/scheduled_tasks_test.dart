import 'package:flutter/material.dart';
import 'package:flutter_rust_bridge/flutter_rust_bridge_for_generated.dart'
    show Int64List;
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/scheduled_tasks_pane.dart';
import 'package:liquid/src/rust/api/details.dart';
import 'package:liquid/src/rust/api/scheduled_tasks.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/settings_page.dart';

import 'chat_kit.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';

BridgeScheduledTask _task(
  String id,
  String title, {
  bool enabled = true,
  String? thread,
  String? failure,
  BridgeDelivery? delivery = BridgeDelivery.queue,
  BridgeRunStatus lastRun = BridgeRunStatus.never,
  BridgeSchedule? schedule,
}) => BridgeScheduledTask(
  automation: BridgeAutomation(
    id: id,
    title: title,
    schedule: schedule ?? _at('07:30', const [1, 3]),
    enabled: enabled,
    lastRun: lastRun,
    delivery: delivery,
  ),
  prompt: 'Read the feeds of $title.',
  thread: thread,
  failure: failure,
);

BridgeSchedule _at(String time, List<int> days) => BridgeSchedule(
  kind: BridgeScheduleKind.fixedTime,
  timeOfDay: time,
  weekdays: Int64List.fromList(days),
);

void main() {
  late FakeAgentHost mac;
  late FakeAgentHost mini;
  late SessionState state;
  var left = 0;

  Future<void> show(
    WidgetTester tester,
    List<BridgeScheduledTask> onMac, [
    List<BridgeScheduledTask>? onMini,
  ]) async {
    left = 0;
    mac = FakeAgentHost()..scheduledTaskList = onMac;
    state = SessionState(mac)..chooseStartRoot(acmeRoot);
    addTearDown(state.dispose);
    if (onMini != null) {
      mini = FakeAgentHost()
        ..environment = 'mini'
        ..scheduledTaskList = onMini;
      await state.addHost('mini.local', mini);
    }
    await pumpApp(
      tester,
      Scaffold(
        body: ScheduledTasksPane(state: state, onLeave: () => left++),
      ),
      size: const Size(800, 900),
    );
    await tester.pumpAndSettle();
  }

  Future<void> choose(WidgetTester tester, String task, String action) async {
    await tap(tester, find.bySemanticsLabel('Actions for $task'));
    await tap(tester, find.text(action).last);
  }

  testWidgets('the tasks of every agent host are listed, and each acts on its '
      'own host', (tester) async {
    await show(
      tester,
      [_task('a', 'Morning', thread: 'thread-1')],
      [
        _task(
          'b',
          'Digest',
          lastRun: BridgeRunStatus.failed,
          failure: 'No model',
        ),
      ],
    );
    expectOne(find.text(state.hostNameOf('mini.local')));
    expectOne(find.text('Read the feeds of Morning.'));
    expectOne(find.text('Failed'));
    expectOne(find.text('No model'));

    await choose(tester, 'Digest', 'Run now');
    await tap(tester, find.bySemanticsLabel('Pause Digest'));
    await choose(tester, 'Digest', 'Steer or start');
    expect(
      mini.calls,
      containsAllInOrder(['run b', 'pause b', 'deliver b steerOrStart']),
    );
    expect(mac.calls.where((call) => call.endsWith(' a')), isEmpty);

    mini.taskNews.add([_task('b', 'Digest', lastRun: BridgeRunStatus.queued)]);
    await tester.pumpAndSettle();
    expectOne(find.text('Queued'));
    expectNone(find.text('No model'));
  });

  testWidgets('a task is deleted only after a confirmation', (tester) async {
    await show(tester, [_task('a', 'Morning')]);
    await choose(tester, 'Morning', 'Delete');
    await tap(tester, find.text('Cancel'));
    expect(mac.calls, isNot(contains('delete a')));
    await choose(tester, 'Morning', 'Delete');
    await tap(tester, find.text('Delete').last);
    expect(mac.calls, contains('delete a'));
  });

  testWidgets('editing starts from what the task holds and sends only what the '
      'person touched, also when the task changed meanwhile', (tester) async {
    final once = BridgeSchedule(
      kind: BridgeScheduleKind.once,
      runAt: '2026-12-24T09:00:30Z',
      weekdays: Int64List(0),
    );
    await show(tester, [
      _task('a', 'Morning', schedule: once, delivery: null),
      _task('b', 'Digest'),
    ]);
    await choose(tester, 'Morning', 'Edit');
    expectNone(find.text('Steer or start'));
    await tester.enterText(
      find.byKey(const Key('routine-prompt')),
      'Read the news.',
    );
    mac.taskNews.add([
      _task('a', 'Evening', schedule: _at('19:00', const []), delivery: null),
      _task('b', 'Digest'),
    ]);
    await tester.pumpAndSettle();
    await tap(tester, find.text('Save'));
    expect(
      mac.taskEdits.single,
      const BridgeTaskEdit(prompt: 'Read the news.'),
    );
    expectNone(find.text('Edit task'));

    await choose(tester, 'Digest', 'Edit');
    expectOne(find.text('07:30'));
    await tap(tester, find.text('Fri'));
    await tap(tester, find.text('Save'));
    final edit = mac.taskEdits.last;
    expect(edit.schedule!.timeOfDay, '07:30');
    expect([for (final day in edit.schedule!.weekdays) day.toInt()], [1, 3, 5]);
    expect((edit.title, edit.prompt, edit.delivery), (null, null, null));

    mac.failures['editScheduledTask'] = 'The task is gone.';
    await choose(tester, 'Digest', 'Edit');
    await tap(tester, find.text('Save'));
    expectOne(find.text('Edit task'));
    expect(state.notice.value!.text, contains('The task is gone.'));
  });

  testWidgets('a host whose tasks cannot be read says why and is asked again', (
    tester,
  ) async {
    await show(tester, const []);
    expectOne(find.textContaining('No scheduled tasks yet.'));
    await tester.pumpWidget(const SizedBox());
    mac.failures['scheduledTasks'] = 'T3 is too old.';
    await pumpApp(
      tester,
      Scaffold(
        body: ScheduledTasksPane(state: state, onLeave: () => left++),
      ),
      size: const Size(800, 900),
    );
    await tester.pumpAndSettle();
    expectOne(find.textContaining('T3 is too old.'));
    mac
      ..failures.clear()
      ..scheduledTaskList = [_task('a', 'Morning')];
    await tap(tester, find.text('Try again'));
    expectOne(find.text('Morning'));
  });

  testWidgets('a routine names its persistent agent and opens its thread', (
    tester,
  ) async {
    await show(tester, const []);
    mac.agentList = [
      agentOf('news-bot', title: 'Avalon', thread: 'agent-thread'),
    ];
    await state.agents.load();
    mac.taskNews.add([_task('a', 'Morning', thread: 'agent-thread')]);
    await tester.pumpAndSettle();
    await tap(tester, find.text('Avalon'));
    expect(left, 1);
    expect(state.thread.key.thread, 'agent-thread');

    await tap(tester, find.text('New task'));
    await tap(tester, find.text('Avalon').first);
    expectOne(find.text('Add routine · news-bot'));
  });

  testWidgets('Settings lists the tasks and closes when one opens its thread', (
    tester,
  ) async {
    final chat = await showChat(
      tester,
      size: const Size(1200, 900),
      threads: [threadOf('thread-2', title: 'Read the news')],
      prepare: (host) =>
          host.scheduledTaskList = [_task('a', 'Morning', thread: 'thread-2')],
    );
    Finder shown(String text) =>
        inside(find.byType(SettingsPage), find.text(text));
    await tap(tester, find.byTooltip('Settings'));
    await tap(tester, shown('Scheduled tasks'));
    expectOne(shown('Morning'));
    await tap(tester, shown('Read the news'));
    expectNone(find.byType(SettingsPage));
    expect(chat.state.thread.key.thread, 'thread-2');
  });
}
