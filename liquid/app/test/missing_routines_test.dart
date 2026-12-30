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

const _none = 'No scheduled tasks yet. A task runs a prompt on a schedule.';
const _here = 'Some routines may be missing here.';
const _unfinishedHere = '$_here The change to a new thread is not finished.';
const _missing = 'Routines of news-bot may be missing from this list.';
const _unfinished = '$_missing Its change to a new thread is not finished.';

MissingRoutines _of(String agent, {bool unfinished = false}) =>
    MissingRoutines(
      agent: 'agent-$agent',
      title: agent,
      unfinished: unfinished,
    );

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

  void tell(
    List<BridgeScheduledTask> tasks, [
    List<MissingRoutines> mayMiss = const [],
  ]) {
    host.mayMiss = mayMiss;
    host.taskNews.add(tasks);
  }

  Future<void> pane(
    WidgetTester tester,
    List<BridgeScheduledTask> listed, {
    FakeAgentHost? other,
  }) async {
    host = FakeAgentHost()
      ..agentList = [agentOf('news-bot', thread: 'thread-1')]
      ..scheduledTaskList = listed;
    state = SessionState(host);
    addTearDown(state.dispose);
    await tester.pump();
    await state.loadStart();
    await state.agents.load();
    if (other != null) await state.addHost('mini.local', other);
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
    List<BridgeScheduledTask>? listed,
  }) async {
    await tester.binding.setSurfaceSize(const Size(900, 1400));
    final tasks = listed ?? [_news(permissions)];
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

  testWidgets('an empty list that may miss routines is not called empty', (
    tester,
  ) async {
    await pane(tester, [_news()]);
    tell([], [_of('news-bot')]);
    await tester.pumpAndSettle();
    expectOne(find.text(_missing));
    expectNone(find.text(_none));
    expectNone(find.text('Morning news'));
    expectOne(find.text('New task'));

    tell([], [_of('news-bot', unfinished: true)]);
    await tester.pumpAndSettle();
    expectOne(find.text(_unfinished));
    expectNone(find.text(_none));

    tell([]);
    await tester.pumpAndSettle();
    expectNone(find.textContaining('may be missing'));
    expectOne(find.text(_none));
  });

  testWidgets('below the listed tasks a line says that others may be missing, '
      'and the listed ones keep their actions', (tester) async {
    await pane(tester, [_news()]);
    tell([_news()], [_of('news-bot', unfinished: true)]);
    await tester.pumpAndSettle();
    expect(
      tester.getTopLeft(find.text(_unfinished)).dy,
      greaterThan(tester.getBottomLeft(find.text('Morning news')).dy),
    );
    await tap(tester, find.bySemanticsLabel('Pause Morning news'));
    expect(host.calls, contains('pause r1 r1 was made'));
    await tap(tester, find.bySemanticsLabel('Actions for Morning news'));
    await tap(tester, find.text('Run now'));
    expect(host.calls, contains('run r1 r1 was made'));

    tell([_news()]);
    await tester.pumpAndSettle();
    expectNone(find.textContaining('may be missing'));
    expectOne(find.text('Morning news'));
  });

  testWidgets('the line stays with its host and names up to two agents', (
    tester,
  ) async {
    final mini = FakeAgentHost()
      ..environment = 'mini'
      ..scheduledTaskList = [];
    await pane(tester, [_news()], other: mini);
    tell([_news()], [_of('news-bot', unfinished: true), _of('Reviewer')]);
    await tester.pumpAndSettle();
    const two =
        'Routines of news-bot and Reviewer may be missing from this list.';
    expectOne(find.text(two));
    expectOne(find.text(_none));
    expect(
      tester.getTopLeft(find.text(two)).dy,
      lessThan(tester.getTopLeft(find.text(state.hostNameOf('mini.local'))).dy),
    );

    tell([_news()], [_of('news-bot'), _of('Reviewer'), _of('notes')]);
    await tester.pumpAndSettle();
    expectOne(find.text('Routines of 3 agents may be missing from this list.'));
  });

  testWidgets('a list that could not be read claims nothing about missing '
      'routines', (tester) async {
    await pane(tester, []);
    tell([], [_of('news-bot')]);
    host.taskNews.addError('T3 is gone.');
    await tester.pumpAndSettle();
    expectOne(find.textContaining('Could not load scheduled tasks'));
    expectNone(find.textContaining('may be missing'));
    expect(state.scheduledTasks.hosts.single.mayMiss, isEmpty);
  });

  for (final permissions in [
    BridgePermissions.fullAccess,
    BridgePermissions.auto,
  ]) {
    testWidgets('the details of an agent with ${permissions.name} say that its '
        'own routines may be missing', (tester) async {
      await card(tester, permissions: permissions);
      expectNone(find.textContaining('may be missing'));

      tell([], [_of('Reviewer', unfinished: true)]);
      await tester.pumpAndSettle();
      expectNone(find.textContaining('may be missing'));

      tell([], [_of('news-bot')]);
      state.thread.automations.value = const [];
      await tester.pumpAndSettle();
      expectOne(find.text(_here));
      expectOne(find.byKey(const Key('add-routine')));

      tell([_news(permissions)], [_of('news-bot', unfinished: true)]);
      state.thread.automations.value = [_news(permissions).automation];
      await tester.pumpAndSettle();
      expectOne(find.text(_unfinishedHere));
      expect(
        tester.getTopLeft(find.text(_unfinishedHere)).dy,
        greaterThan(tester.getBottomLeft(find.text('Morning news')).dy),
      );

      tell([_news(permissions)]);
      await tester.pumpAndSettle();
      expectNone(find.textContaining('may be missing'));
    });
  }
}
