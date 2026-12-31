import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/scheduled_tasks_pane.dart';
import 'package:liquid/src/rust/api/scheduled_tasks.dart';
import 'package:liquid/src/rust/api/session.dart';
import 'package:liquid/src/rust/third_party/meta_harness_core.dart';
import 'package:liquid/src/session/session_state.dart';

import 'card_harness.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';
import 'scheduled_tasks_kit.dart';

const _changed = '“Morning news” changed. Check it again.';

BridgeScheduledTask _news([
  BridgePermissions permissions = .fullAccess,
  String made = 'r1 was made',
]) {
  final task = scheduledTaskOf(
    'r1',
    'Morning news',
    thread: 'thread-1',
    setup: setupOf(permissions),
  );
  return BridgeScheduledTask(
    automation: task.automation.copyMade(made),
    prompt: task.prompt,
    thread: task.thread,
    setup: task.setup,
  );
}

void main() {
  late FakeAgentHost host;
  late SessionState state;

  Future<void> pane(
    WidgetTester tester,
    List<BridgeScheduledTask> listed,
  ) async {
    host = FakeAgentHost()
      ..agentList = [agentOf('news-bot', thread: 'thread-1')]
      ..scheduledTaskList = listed;
    state = SessionState(host);
    addTearDown(state.dispose);
    await tester.pump();
    await state.loadStart();
    await state.agents.load();
    await pumpApp(
      tester,
      Scaffold(
        body: ScheduledTasksPane(state: state, onLeave: () {}),
      ),
      size: const Size(800, 900),
    );
    await tester.pumpAndSettle();
  }

  Future<void> card(
    WidgetTester tester, {
    BridgePermissions permissions = .fullAccess,
  }) async {
    await tester.binding.setSurfaceSize(const Size(900, 1400));
    final tasks = [_news(permissions)];
    state = await pumpCard(
      tester,
      session: FakeSession()
        ..automationList = [for (final task in tasks) task.automation],
      agents: [
        agentOf('news-bot', thread: 'thread-1', permissions: permissions),
      ],
      height: 1200,
      prepare: (made) => host = made..scheduledTaskList = tasks,
    );
    await tester.pumpAndSettle();
  }

  for (final (action, call) in [
    ('Pause', 'setScheduledTaskEnabled'),
    ('Save', 'editScheduledTask'),
    ('Delete', 'deleteScheduledTask'),
    ('Steer or start', 'setScheduledTaskDelivery'),
    ('Run now', 'runScheduledTask'),
  ]) {
    testWidgets('$action on a routine the host no longer knows says so and '
        'reads the list again, without a second try', (tester) async {
      await pane(tester, [_news()]);
      if (action == 'Pause') {
        host.failures[call] = FakeAgentHost.changed;
        host.scheduledTaskList = [_news(.fullAccess, 'later')];
        await tap(tester, find.bySemanticsLabel('Pause Morning news'));
      } else {
        await tap(tester, find.bySemanticsLabel('Actions for Morning news'));
        if (action == 'Save') await tap(tester, find.text('Edit'));
        if (action == 'Delete') await tap(tester, find.text('Delete'));
        host.failures[call] = FakeAgentHost.changed;
        host.scheduledTaskList = [_news(.fullAccess, 'later')];
        await tap(tester, find.text(action).last);
      }
      expect(state.notice.value?.text, _changed);
      expect(host.reads['scheduledTasks'], 2);
      expect(host.calls.where((call) => call.contains(' r1 ')), [
        contains(' r1 r1 was made'),
      ]);
      final listed = state.scheduledTasks.hosts.single;
      expect(listed.tasks!.single.automation.createdAt, 'later');
      expect(listed.problem, isNull);
    });
  }

  testWidgets('the details leave out the missing routines of another agent', (
    tester,
  ) async {
    await card(tester);
    host.mayMiss = const [
      MissingRoutines(agent: 'a', title: 'a', unfinished: true),
    ];
    host.taskNews.add(host.scheduledTaskList!);
    await tester.pumpAndSettle();
    expectNone(find.textContaining('may be missing'));
  });

  testWidgets('a paused routine is turned on by the creation time it was shown '
      'with', (tester) async {
    await pane(tester, [scheduledTaskOf('b', 'Digest', enabled: false)]);
    host.mayMiss = const [
      MissingRoutines(agent: 'a', title: 'a', unfinished: true),
    ];
    host.taskNews.add(host.scheduledTaskList!);
    await tester.pumpAndSettle();
    await tap(tester, find.bySemanticsLabel('Resume Digest'));
    expect(host.calls, contains('resume b b was made'));
  });

  testWidgets('another failure is told as it is and reads nothing again', (
    tester,
  ) async {
    await pane(tester, [_news()]);
    host.failures['setScheduledTaskEnabled'] = 'T3 did not answer.';
    await tap(tester, find.bySemanticsLabel('Pause Morning news'));
    expect(state.notice.value?.text, contains('T3 did not answer.'));
    expect(host.reads['scheduledTasks'], 1);
  });

  testWidgets('while the list is read again the others stay, and an answer of '
      'the earlier reading no longer counts', (tester) async {
    final other = scheduledTaskOf('b', 'Digest');
    await pane(tester, [_news(), other]);
    final gate = host.gates['scheduledTasks'] = Completer();
    host.failures['setScheduledTaskEnabled'] = FakeAgentHost.changed;
    await tap(tester, find.bySemanticsLabel('Pause Morning news'));
    expectNone(find.text('Loading scheduled tasks…'));
    await tap(tester, find.bySemanticsLabel('Pause Digest'));
    expect(host.calls, contains('pause b b was made'));
    host.taskNews.add([]);
    await tester.pumpAndSettle();
    expectOne(find.text('Digest'));
    host.scheduledTaskList = [other];
    gate.complete();
    await tester.pumpAndSettle();
    expectNone(find.text('Morning news'));
    expectOne(find.text('Digest'));
  });

  for (final (action, permissions, call) in [
    ('Pause', BridgePermissions.fullAccess, 'setAutomationEnabled'),
    ('Pause…', BridgePermissions.auto, 'setAutomationEnabled'),
    ('Delete…', BridgePermissions.auto, 'deleteScheduledTask'),
    ('Steer or start', BridgePermissions.fullAccess, 'setAutomationDelivery'),
    ('Run now', BridgePermissions.fullAccess, 'runAutomationNow'),
  ]) {
    testWidgets('in the details $action of a replaced routine says so and '
        'reads both lists again', (tester) async {
      await card(tester, permissions: permissions);
      final session = host.session;
      final onHost = call == 'deleteScheduledTask';
      (onHost ? host.failures : session.failures)[call] = FakeAgentHost.changed;
      final later = _news(permissions, 'later');
      session.automationList = [later.automation];
      host.scheduledTaskList = [later];
      switch (action) {
        case 'Pause':
          await tap(tester, find.byType(Switch));
        case 'Run now':
          await tap(tester, find.byTooltip('Run now'));
        case 'Steer or start':
          await tap(tester, find.byTooltip('Delivery'));
          await tap(tester, find.text(action));
        default:
          await tap(tester, find.text(action));
          await tap(tester, find.text(action.replaceAll('…', '')));
      }
      expect(state.notice.value?.text, _changed);
      expect(state.thread.automations.value.single.createdAt, 'later');
      final listed = state.scheduledTasks.hosts.single.tasks!.single;
      expect(listed.automation.createdAt, 'later');
      expect(
        [
          ...host.calls,
          ...session.calls,
        ].where((call) => call.contains(' r1 ')),
        [contains(' r1 r1 was made')],
      );
    });
  }
}
