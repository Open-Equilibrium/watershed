import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/agent_chat.dart';
import 'package:liquid/src/agent/scheduled_tasks_pane.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/rust/api/agents.dart';
import 'package:liquid/src/rust/api/details.dart';
import 'package:liquid/src/rust/api/scheduled_tasks.dart';
import 'package:liquid/src/rust/api/session.dart';
import 'package:liquid/src/session/routine_access.dart';
import 'package:liquid/src/session/session_state.dart';

import 'card_automations_test.dart' show daily;
import 'card_harness.dart';
import 'chat_kit.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';
import 'scheduled_tasks_kit.dart';

const _box = 'ws://studio:3774';
const _limited =
    'Liquid can only show, pause and delete “Check links”. This routine does '
    'not have Full Access here.';
const _unreadable =
    'Liquid could not read the permission mode of “Check links”. Until it can, '
    'Liquid only shows, pauses and deletes it.';
const _pauseUnknown =
    'It stops running on Mac Mini. Liquid may not be able to turn it on again, '
    'because it could not read the permission mode of this routine.';
const _pauseLimited =
    'It stops running on Mac Mini. Liquid cannot turn it on again, because '
    'this routine does not have Full Access there.';

BridgeScheduledTask _task(
  String id,
  String title,
  BridgePermissions? permissions, {
  bool enabled = true,
}) => scheduledTaskOf(
  id,
  title,
  enabled: enabled,
  thread: 'thread-1',
  setup: permissions == null ? null : setupOf(permissions),
);

Finder get pause => find.bySemanticsLabel('Pause… Check links');
Finder get delete => find.bySemanticsLabel('Delete… Check links');
Finder get run => find.bySemanticsLabel('Run Check links now');
final toggle = find.byType(Switch);

typedef _Card = ({SessionState state, FakeAgentHost host});

void main() {
  Future<_Card> card(
    WidgetTester tester,
    List<BridgeScheduledTask>? listed, {
    List<BridgeAutomation>? shown,
    BridgePermissions agent = .fullAccess,
    void Function(FakeAgentHost host)? prepare,
  }) async {
    await tester.binding.setSurfaceSize(const Size(900, 1400));
    late FakeAgentHost host;
    final links = scheduledTaskOf('r2', 'Check links').automation;
    final state = await pumpCard(
      tester,
      session: FakeSession()..automationList = shown ?? [links],
      agents: [agentOf('news-bot', thread: 'thread-1', permissions: agent)],
      address: _box,
      height: 1200,
      prepare: (made) {
        host = made
          ..hostName = 'Mac Mini'
          ..scheduledTaskList = listed;
        prepare?.call(made);
      },
    );
    await tester.pumpAndSettle();
    return (state: state, host: host);
  }

  void expectLimited({String? caption}) {
    expectOne(pause);
    expectOne(delete);
    expectNone(run);
    expectNone(toggle);
    for (final known in [_limited, _unreadable]) {
      expect(
        find.text(known).evaluate(),
        hasLength(known == caption ? 1 : 0),
        reason: known,
      );
    }
  }

  void expectAll() {
    expectNone(pause);
    expectNone(delete);
    expectOne(run);
    expectOne(toggle);
    expectNone(find.text(_limited));
    expectNone(find.text(_unreadable));
  }

  testWidgets('a routine without Full Access is limited on its own, while the '
      'others of its agent keep every action', (tester) async {
    final shown = await card(
      tester,
      [
        _task('r1', 'Morning news', .fullAccess),
        _task('r2', 'Check links', .auto),
      ],
      shown: [
        _task('r1', 'Morning news', .fullAccess).automation,
        _task('r2', 'Check links', .auto).automation,
      ],
    );
    expectOne(find.bySemanticsLabel('Run Morning news now'));
    expectOne(toggle);
    expectOne(pause);
    expectOne(delete);
    expectNone(run);
    expectOne(find.text(_limited));

    await tap(tester, pause);
    expectOne(find.text(_pauseLimited));
    await tap(tester, find.text('Cancel'));
    expect(shown.host.session.calls, isNot(contains(contains('r2'))));
    await tap(tester, pause);
    await tap(tester, find.widgetWithText(PrimaryButton, 'Pause'));
    expect(
      shown.host.session.calls.where((call) => call.contains('r2')),
      hasLength(1),
    );
    await tap(tester, delete);
    expectOne(
      find.text(
        'This deletes the routine on Mac Mini. Liquid cannot bring it back.',
      ),
    );
  });

  for (final permissions in BridgePermissions.values) {
    testWidgets('the mode ${permissions.name} of a matching routine decides '
        'what is offered', (tester) async {
      await card(tester, [_task('r2', 'Check links', permissions)]);
      if (permissions == .fullAccess) {
        expectAll();
      } else {
        expectLimited(caption: _limited);
      }
    });
  }

  final links = _task('r2', 'Check links', .fullAccess);
  final unknown = <String, List<BridgeScheduledTask>>{
    'no entry': [_task('r1', 'Check links', .fullAccess)],
    'an entry without a mode': [_task('r2', 'Check links', null)],
    'a routine that was made again': [
      BridgeScheduledTask(
        automation: links.automation.copyMade('later'),
        prompt: links.prompt,
        thread: links.thread,
        setup: links.setup,
      ),
    ],
  };
  for (final MapEntry(key: what, value: listed) in unknown.entries) {
    testWidgets('$what leaves the mode unknown, so pausing asks first', (
      tester,
    ) async {
      await card(tester, listed);
      expectLimited(caption: _unreadable);
      await tap(tester, pause);
      expectOne(find.text(_pauseUnknown));
    });
  }

  testWidgets('two routines without a creation time never count as the same', (
    tester,
  ) async {
    final nameless = links.automation.copyMade('');
    await card(
      tester,
      [
        BridgeScheduledTask(
          automation: nameless,
          prompt: links.prompt,
          thread: links.thread,
          setup: links.setup,
        ),
      ],
      shown: [nameless],
    );
    expectLimited(caption: _unreadable);
  });

  testWidgets('while the list loads only safe actions show, and nothing claims '
      'it could not be read', (tester) async {
    final gate = Completer<void>();
    await card(tester, [
      links,
    ], prepare: (host) => host.gates['scheduledTasks'] = gate);
    expectLimited();
    gate.complete();
    await tester.pumpAndSettle();
    expectAll();
  });

  testWidgets('a list that fails after it was read no longer counts', (
    tester,
  ) async {
    final shown = await card(tester, [links]);
    expectAll();
    shown.host.taskNews.addError('secret detail');
    await tester.pumpAndSettle();
    expectLimited(caption: _unreadable);
    expectNone(find.textContaining('secret detail'));
  });

  testWidgets('a mode changed in T3 shows at once, both ways', (tester) async {
    final shown = await card(tester, [links]);
    expectAll();
    shown.host.taskNews.add([_task('r2', 'Check links', .supervised)]);
    await tester.pumpAndSettle();
    expectLimited(caption: _limited);
    shown.host.taskNews.add([links]);
    await tester.pumpAndSettle();
    expectAll();
  });

  testWidgets('the same routine on another host says nothing about this one', (
    tester,
  ) async {
    final shown = await card(tester, [_task('r2', 'Check links', null)]);
    await shown.state.addHost(
      'ws://other:3774',
      FakeAgentHost()
        ..environment = 'other'
        ..scheduledTaskList = [links],
    );
    await tester.pumpAndSettle();
    expectLimited(caption: _unreadable);
  });

  testWidgets('once the host is gone its last list no longer counts', (
    tester,
  ) async {
    final shown = await card(tester, [links]);
    shown.state.failHost(_box, 'The connection closed.');
    await tester.pumpAndSettle();
    expectNone(run);
    expectNone(toggle);
  });

  testWidgets('a moment without any routine keeps the reader, so they return '
      'with every action at once', (tester) async {
    final shown = await card(tester, [links]);
    shown.host.taskNews.add([]);
    shown.state.thread.automations.value = [];
    await tester.pumpAndSettle();
    expectNone(find.text('Check links'));
    expectOne(find.text('Automations'));
    shown.host.taskNews.add([links]);
    shown.state.thread.automations.value = [links.automation];
    await tester.pump();
    expectAll();
    expect(shown.host.reads['scheduledTasks'], 1);
  });

  testWidgets('an open menu in the details closes when its routine is '
      'replaced', (tester) async {
    final shown = await card(tester, [links]);
    await tap(tester, find.bySemanticsLabel('Delivery of Check links'));
    final again = links.automation.copyMade('later');
    shown.host.taskNews.add([
      BridgeScheduledTask(
        automation: again,
        prompt: links.prompt,
        thread: links.thread,
        setup: links.setup,
      ),
    ]);
    shown.state.thread.automations.value = [again];
    await tester.pumpAndSettle();
    expectNone(find.text('Steer or start'));
  });

  testWidgets('an agent without Full Access stays limited before and after the '
      'list answers and when it fails, and shows no other routine', (
    tester,
  ) async {
    const refused = 'news-bot does not have Full Access here.';
    final gate = Completer<void>();
    final shown = await card(
      tester,
      [links, _task('r9', 'Payroll', .fullAccess)],
      agent: .auto,
      prepare: (host) => host.gates['scheduledTasks'] = gate,
    );
    Future<void> expectClosed() async {
      await tester.pumpAndSettle();
      expectLimited();
      expectNone(find.byTooltip('Delivery'));
      expectOne(find.textContaining('delete these. $refused'));
      await tap(tester, find.byKey(const Key('add-routine')));
      expectNone(find.text('Add routine · news-bot'));
      expectNone(find.textContaining('Payroll'));
      expectNone(find.textContaining('may be missing'));
      expect(shown.host.calls, isNot(contains(contains(' r'))));
      expect(shown.host.session.calls, isNot(contains(contains(' r'))));
    }

    await expectClosed();
    gate.complete();
    await expectClosed();
    shown.host.taskNews.add([_task('r9', 'Payroll', .fullAccess)]);
    await expectClosed();
    shown.host.taskNews.addError('secret detail');
    await expectClosed();
    expectNone(find.textContaining('secret detail'));
    expect(shown.state.notice.value, isNull);
  });

  testWidgets('the details and the scheduled tasks share one reader per host, '
      'which ends with the last of them', (tester) async {
    final shown = await card(tester, [links]);
    final tasks = shown.state.scheduledTasks;
    void heard() {}
    tasks.addListener(heard);
    await tester.pumpAndSettle();
    expect(shown.host.reads['scheduledTasks'], 1);
    tasks.removeListener(heard);
    await tester.pumpAndSettle();
    expect(shown.host.taskNews.hasListener, isTrue);
    await tester.pumpWidget(const SizedBox());
    await tester.pumpAndSettle();
    expect(shown.host.taskNews.hasListener, isFalse);
    expect(tasks.hosts, isEmpty);
    shown.state.failHost(_box, 'The connection closed.');
    final fresh = FakeAgentHost();
    await shown.state.addHost(_box, fresh);
    await tester.pumpAndSettle();
    expect(fresh.reads['scheduledTasks'], isNull);
  });

  group('in the scheduled tasks', () {
    Future<_Card> pane(
      WidgetTester tester,
      List<BridgeScheduledTask> listed,
    ) async {
      final host = FakeAgentHost()
        ..hostName = 'Mac Mini'
        ..agentList = [agentOf('news-bot', thread: 'thread-1')]
        ..scheduledTaskList = listed;
      final state = SessionState(host);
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
      return (state: state, host: host);
    }

    for (final (permissions, refused, asks) in [
      (
        BridgePermissions.auto,
        'This routine does not have Full Access there',
        'Liquid cannot turn it on again, because this routine does not have '
            'Full Access there.',
      ),
      (
        null,
        'Liquid could not read the permission mode of this routine',
        'Liquid may not be able to turn it on again, because it could not '
            'read the permission mode of this routine.',
      ),
    ]) {
      testWidgets('a routine with ${permissions?.name ?? 'an unknown mode'} is '
          'only paused and deleted', (tester) async {
        final shown = await pane(tester, [
          _task('r2', 'Check links', permissions),
          _task('r3', 'Old links', permissions, enabled: false),
        ]);
        await tap(tester, find.bySemanticsLabel('Pause Check links'));
        expectOne(find.textContaining(asks));
        await tap(tester, find.text('Cancel'));
        expect(shown.host.calls, isNot(contains(contains('r2'))));
        final resume = find.descendant(
          of: find.bySemanticsLabel('Resume Old links'),
          matching: toggle,
        );
        expect(tester.widget<Switch>(resume).onChanged, isNull);
        await tap(tester, find.bySemanticsLabel('Actions for Check links'));
        expect(find.byTooltip(refused), findsNWidgets(4));
        await tap(tester, find.text('Delete').last);
        expectOne(find.textContaining('Liquid cannot bring it back.'));
      });
    }

    testWidgets('a routine asked for opens for editing only with Full Access, '
        'also when its list was already read', (tester) async {
      for (final (permissions, opens) in [
        (BridgePermissions.fullAccess, true),
        (BridgePermissions.auto, false),
        (null, false),
      ]) {
        final shown = await pane(tester, [
          _task('r2', 'Check links', permissions),
        ]);
        await tester.pumpWidget(const SizedBox());
        void heard() {}
        shown.state.scheduledTasks.addListener(heard);
        await tester.pumpAndSettle();
        shown.state.taskAsked.value = (address: null, task: 'r2');
        await pumpApp(
          tester,
          Scaffold(
            body: ScheduledTasksPane(state: shown.state, onLeave: () {}),
          ),
          size: const Size(800, 900),
        );
        await tester.pumpAndSettle();
        expect(
          find.text('Edit task').evaluate(),
          hasLength(opens ? 1 : 0),
          reason: '$permissions',
        );
        shown.state.scheduledTasks.removeListener(heard);
        await tester.pumpWidget(const SizedBox());
      }
    });

    BridgeScheduledTask again(BridgeScheduledTask task) => BridgeScheduledTask(
      automation: task.automation.copyMade('later'),
      prompt: task.prompt,
      thread: task.thread,
      setup: task.setup,
    );

    for (final (what, returns, acts) in [
      ('and returns as it was', <BridgeScheduledTask>[], true),
      ('and returns as another one', [again(links)], false),
      ('and stays away', null, false),
    ]) {
      testWidgets('a routine that leaves the list under an open question $what '
          'is ${acts ? '' : 'not '}acted on', (tester) async {
        for (final (action, permissions) in [
          ('Pause', BridgePermissions.auto),
          ('Delete', BridgePermissions.fullAccess),
          ('Save', BridgePermissions.fullAccess),
        ]) {
          final task = _task('r2', 'Check links', permissions);
          final shown = await pane(tester, [task]);
          if (action == 'Pause') {
            await tap(tester, find.bySemanticsLabel('Pause Check links'));
          } else {
            await tap(tester, find.bySemanticsLabel('Actions for Check links'));
            await tap(
              tester,
              find.text(action == 'Save' ? 'Edit' : 'Delete').last,
            );
          }
          shown.host.taskNews.add([]);
          await tester.pumpAndSettle();
          expect(shown.state.notice.value, isNull);
          if (returns != null) {
            shown.host.taskNews.add(acts ? [task] : returns);
            await tester.pumpAndSettle();
          }
          await tap(tester, find.text(action).last);
          expect(
            shown.host.calls
                .where((call) => call.endsWith(' r2 r2 was made'))
                .length,
            acts ? 1 : 0,
            reason: action,
          );
          expect(
            shown.state.notice.value?.text,
            acts ? isNull : '“Check links” changed. Check it again.',
          );
          await tester.pumpWidget(const SizedBox());
        }
      });
    }

    testWidgets('an open menu closes when its routine is replaced, and its '
        'webhook is not renewed', (tester) async {
      final shown = await pane(tester, [links]);
      await tap(tester, find.bySemanticsLabel('Actions for Check links'));
      shown.host.taskNews.add([again(links)]);
      await tester.pumpAndSettle();
      expectNone(find.text('Steer or start'));
      final tasks = shown.state.scheduledTasks;
      await tasks.renewWebhook(tasks.hosts.single, links.automation);
      expect(shown.host.calls, isNot(contains(contains('r2'))));
      expect(
        shown.state.notice.value?.text,
        '“Check links” changed. Check it again.',
      );
    });

    testWidgets('a routine asked for in the gap is no longer called '
        'unavailable once it is back', (tester) async {
      final shown = await pane(tester, []);
      await tester.pumpWidget(const SizedBox());
      shown.state.taskAsked.value = (address: null, task: 'r2');
      await pumpApp(
        tester,
        Scaffold(
          body: ScheduledTasksPane(state: shown.state, onLeave: () {}),
        ),
        size: const Size(800, 900),
      );
      await tester.pumpAndSettle();
      const away = 'This task is unavailable in Liquid.';
      expectOne(find.text(away));
      shown.host.taskNews.add([links]);
      await tester.pumpAndSettle();
      expectNone(find.text(away));
      expectOne(find.text('Check links'));
      expectNone(find.text('Edit task'));
    });

    testWidgets('trying again forgets the list from before the failure', (
      tester,
    ) async {
      final shown = await pane(tester, [links]);
      final tasks = shown.state.scheduledTasks;
      expect(tasks.accessOf(shown.host, links.automation), RoutineAccess.full);
      shown.host.taskNews.addError('The connection closed.');
      await tester.pumpAndSettle();
      final gate = shown.host.gates['scheduledTasks'] = Completer();
      await tap(tester, find.text('Try again'));
      expect(
        tasks.accessOf(shown.host, links.automation),
        RoutineAccess.loading,
      );
      expectOne(find.text('Loading scheduled tasks…'));
      gate.complete();
      await tester.pumpAndSettle();
      expectOne(find.text('Check links'));
    });

    testWidgets('with Full Access nothing changes', (tester) async {
      final shown = await pane(tester, [links]);
      await tap(tester, find.bySemanticsLabel('Pause Check links'));
      expectNone(find.byType(ActionDialog));
      expect(shown.host.calls, contains(contains('r2')));
    });
  });

  group('before a proposed routine is applied', () {
    Future<ChatBench> chat(
      WidgetTester tester, {
      required BridgeAgentChangeKind kind,
      String? before,
      String? after,
      BridgeAutomation? routine,
      bool applies = true,
    }) async {
      final shown = await showChat(
        tester,
        open: 'thread-1',
        transcript: [userMessage(1, 'Read our feeds.'), reply(1, 'Done.')],
        turns: [turnOf(1, checkpoint: false, startedMs: 1000)],
        prepare: (host) => host
          ..agentList = [agentOf('news-bot', thread: 'thread-1')]
          ..changeList = [
            BridgeAgentChange(
              id: 1,
              thread: 'thread-1',
              shownIn: 'thread-1',
              turn: 1,
              kind: kind,
              before: before,
              after: after,
              routine: routine,
              undone: false,
              held: true,
              outsideLiquid: false,
              applies: applies,
              createdMs: 1000,
            ),
          ],
      );
      return shown;
    }

    final apply = find.byKey(const Key('change-1-Apply'));
    BridgeAutomation every({
      bool enabled = true,
      BridgeSchedule schedule = const BridgeSchedule(
        kind: .interval,
        everyMs: 3600000,
        weekdays: [],
      ),
    }) => scheduledTaskOf(
      'r2',
      'Check links',
      enabled: enabled,
      schedule: schedule,
    ).automation;
    const raise = 'until you give this routine Full Access in T3 Code.';
    const auto = '{"runtimeMode":"auto"}';

    for (final (what, after, routine, says) in [
      (
        'on its schedule',
        auto,
        every(),
        'It will run on Mac Mini on its schedule: every 60 min. Liquid can '
            'pause or delete it, but cannot turn it on again $raise',
      ),
      (
        'on certain days',
        '{"runtimeMode":"approval-required"}',
        every(schedule: daily('16:00', weekdays: const [5])),
        'It will run on Mac Mini on its schedule: Fri at 16:00. Liquid can '
            'pause or delete it, but cannot turn it on again $raise',
      ),
      (
        'paused',
        '{"runtimeMode":"auto-accept-edits"}',
        every(enabled: false),
        'It will be added on Mac Mini, paused. Liquid can delete it, but '
            'cannot turn it on $raise',
      ),
      (
        'with a mode Liquid does not know',
        '{"runtimeMode":"new-mode"}',
        every(),
        'It will run on Mac Mini on its schedule: every 60 min. Liquid could '
            'not read its permission mode. If it does not have Full Access, '
            'Liquid can pause or delete it, but cannot turn it on again $raise',
      ),
      (
        'paused with an unreadable mode',
        'not readable',
        every(enabled: false),
        'It will be added on Mac Mini, paused. Liquid could not read its '
            'permission mode. If it does not have Full Access, Liquid can '
            'delete it, but cannot turn it on $raise',
      ),
    ]) {
      testWidgets('it says what happens $what', (tester) async {
        final shown = await chat(
          tester,
          kind: .routineAdded,
          after: after,
          routine: routine,
        );
        await tap(tester, apply);
        expectOne(find.text('Apply “Check links”?'));
        final host = shown.state.hostNameOf(null);
        expectOne(find.text(says.replaceFirst('Mac Mini', host)));
        await tap(tester, find.text('Cancel'));
        expect(
          shown.host.calls,
          isNot(contains('agent apply agent-news-bot 1')),
        );
        await tap(tester, apply);
        await tap(tester, find.widgetWithText(PrimaryButton, 'Apply'));
        expect(shown.host.calls, contains('agent apply agent-news-bot 1'));
      });
    }

    testWidgets('a routine with Full Access or its removal is applied without '
        'a question', (tester) async {
      for (final (kind, before, after) in [
        (
          BridgeAgentChangeKind.routineAdded,
          null,
          '{"runtimeMode":"full-access"}',
        ),
        (BridgeAgentChangeKind.routineRemoved, auto, null),
      ]) {
        final shown = await chat(
          tester,
          kind: kind,
          before: before,
          after: after,
          routine: every(),
        );
        await tap(tester, apply);
        expectNone(find.byType(ActionDialog));
        expect(shown.host.calls, contains('agent apply agent-news-bot 1'));
        await tester.pumpWidget(const SizedBox());
      }
    });

    testWidgets('a waiting change of a limited routine says why it cannot be '
        'applied, and only then', (tester) async {
      final why = find.text('Cannot be applied without Full Access.');
      const full = '{"runtimeMode":"full-access"}';
      for (final (before, applies, says) in [
        (auto, false, true),
        (auto, true, false),
        (full, false, false),
        ('not readable', false, false),
      ]) {
        await chat(
          tester,
          kind: .routineChanged,
          before: before,
          after: full,
          routine: every(),
          applies: applies,
        );
        expect(why.evaluate(), hasLength(says ? 1 : 0), reason: before);
        expect(apply.evaluate(), hasLength(applies ? 1 : 0));
        expectOne(find.byKey(const Key('change-1-Discard')));
        await tester.pumpWidget(const SizedBox());
      }
    });

    testWidgets('each link of the change is its own button', (tester) async {
      await chat(tester, kind: .routineAdded, after: auto, routine: every());
      for (final label in ['Apply', 'Discard']) {
        expect(
          tester.getSemantics(find.byKey(Key('change-1-$label'))),
          isSemantics(label: label, isButton: true, hasTapAction: true),
        );
      }
      expect(find.byType(AgentChangeLines), findsWidgets);
    });
  });
}
