import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/action_area.dart';
import 'package:liquid/src/agent/chat_settings.dart';
import 'package:liquid/src/agent/handoff_dialog.dart';
import 'package:liquid/src/agent/session_menus.dart';
import 'package:liquid/src/agent/threads_menu.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/rust/api/agents.dart';
import 'package:liquid/src/rust/api/handoff.dart';
import 'package:liquid/src/rust/api/session.dart';
import 'package:liquid/src/rust/api/thread.dart';
import 'package:liquid/src/rust/third_party/meta_harness_core.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/session/thread_selection.dart';

import 'chat_kit.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';

const _direct = 'Any tasks created directly in T3 Code';
const _soon = 'News bot will continue in a new thread soon';
const _now = 'Continuing in a new thread when this turn ends';
const _current =
    'News bot continues in a new thread with its scheduled tasks managed by '
    'Liquid. Liquid does not move or recreate tasks created directly in T3 '
    'Code.';
const _history = 'This permanently clears conversation history for';

const _earlier =
    'Tasks created directly in T3 Code may still belong to this thread. '
    'Liquid does not move or recreate them.';
const _bulkEarlier =
    'Tasks created directly in T3 Code may still belong to earlier threads of '
    'News bot. Liquid does not move or recreate them.';
const _moves =
    'News bot’s scheduled tasks managed by Liquid move with it, as do those '
    'that came with an earlier move and still wait. They are '
    'paused until you start them on Studio. Tasks created directly in T3 Code '
    'stay on Mac Mini and may continue there.';
const _readOnly = 'This copy is read-only.';
const _mayRun =
    '$_readOnly Its routines managed by Liquid are paused here; start them on '
    'Studio. Tasks created directly in T3 Code may still run here.';

BridgeAgent _bot({String thread = 'current', List<String>? threads}) => agentOf(
  'news-bot',
  title: 'News bot',
  thread: thread,
  threads: threads ?? ['current', 'before'],
);

void main() {
  setUp(readPlainMarkdown);

  Future<ChatBench> show(
    WidgetTester tester, {
    String open = 'current',
    int? tokens,
    bool agent = true,
    List<BridgeAgent> others = const [],
    BridgeHandoff? handoff,
    String? left,
    List<BridgeAgentChange> changes = const [],
    Size size = const Size(1600, 900),
    List<BridgeTranscriptItem> transcript = const [],
  }) => showChat(
    tester,
    open: open,
    size: size,
    chat: ChatSettingsController(const ChatSettings(confirmDelete: false)),
    transcript: transcript,
    turns: [
      if (transcript.isNotEmpty) turnOf(1, checkpoint: false, startedMs: 1000),
    ],
    threads: [
      for (final id in ['current', 'before', 'plain', 'a', 'b', 'c'])
        threadOf(
          id,
          title: 'Thread $id',
          agent: id == open && left != null
              ? BridgeThreadAgent(id: 'agent-9', title: left, current: false)
              : null,
        ),
    ],
    prepare: (host) {
      host.agentList = [if (agent) _bot(), ...others];
      host.changeList = changes;
      host.handoffOptionList = [
        const BridgeHandoffOption(
          environmentId: 'env-studio',
          label: 'Studio',
          projectSelectionRequired: false,
          projectChoices: [],
        ),
      ];
      host.session
        ..id = open
        ..current = snapshotOf(
          transcript: transcript,
          turns: [
            if (transcript.isNotEmpty)
              turnOf(1, checkpoint: false, startedMs: 1000),
          ],
          handoff: handoff,
        )
        ..contextWindow = tokens == null
            ? null
            : BridgeContext(tokens: tokens, window: 1000);
    },
  );

  HostThread listed(ChatBench bench, String id) =>
      bench.state.listedThread(id, bench.host)!;

  Future<void> delete(ChatBench bench, WidgetTester tester, String id) async {
    confirmDeleteSession(
      tester.element(find.byType(ActionArea).first),
      bench.state,
      listed(bench, id),
    ).ignore();
    await tester.pumpAndSettle();
  }

  for (final (id, warning) in [('current', _current), ('before', _earlier)]) {
    testWidgets('deleting the $id thread of an agent always asks and says what '
        'happens to its tasks', (tester) async {
      final bench = await show(tester);
      await delete(bench, tester, id);
      expectOne(find.text('$_history this thread.'));
      expectOne(find.text(warning));
      expect(bench.host.calls, isNot(contains(startsWith('delete '))));
      await tap(tester, find.widgetWithText(DangerButton, 'Delete thread'));
      expect(bench.host.calls, contains('delete $id worktree=false'));
    });
  }

  testWidgets('deleting another thread still follows the setting', (
    tester,
  ) async {
    final bench = await show(tester);
    await delete(bench, tester, 'plain');
    expectNone(find.byType(DangerButton));
    expect(bench.host.calls, contains('delete plain worktree=false'));
  });

  Future<void> choose(
    ChatBench bench,
    WidgetTester tester,
    List<String> ids,
  ) async {
    final threads = [for (final id in ids) listed(bench, id)];
    final selection = ThreadSelection()..order = threads;
    addTearDown(selection.dispose);
    threads.forEach(selection.add);
    final menu = ThreadsMenu(
      context: tester.element(find.byType(ActionArea).first),
      state: bench.state,
      selection: selection,
      now: DateTime(2026),
    );
    menu.actions.last!.onSelected();
    await tester.pumpAndSettle();
  }

  Iterable<String> deleted(ChatBench bench) =>
      bench.host.calls.where((call) => call.startsWith('delete '));

  testWidgets('deleting several threads asks once for all of them, and tells '
      'current from earlier threads', (tester) async {
    final bench = await show(tester);
    await choose(bench, tester, ['before', 'plain']);
    expectOne(find.text('Delete 2 threads?'));
    expectOne(find.text('$_history these threads.'));
    expectOne(find.text(_bulkEarlier));
    expectNone(find.text(_current));
    expectOne(find.text('Cancel'));
    await tap(tester, find.text('Cancel'));
    expectNone(find.byType(DangerDialog));
    expect(deleted(bench), isEmpty);

    await choose(bench, tester, ['current', 'plain', 'a']);
    expectOne(find.text(_current));
    expectNone(find.text(_bulkEarlier));
    await tap(tester, find.widgetWithText(DangerButton, 'Delete'));
    expectNone(find.byType(DangerDialog));
    expect(deleted(bench), hasLength(3));
  });

  testWidgets('deleting threads of several agents lists them, and tells those '
      'of the same name apart by project and host', (tester) async {
    final bench = await show(
      tester,
      others: [
        agentOf('other', title: 'News bot', thread: 'b', threads: ['b', 'a']),
        agentOf('release-bot', thread: 'c'),
      ],
    );
    final studio = FakeAgentHost()
      ..environment = 'env-studio'
      ..agentList = [agentOf('news-bot', title: 'News bot', thread: 'there')]
      ..threadList = [threadOf('there', title: 'Thread there')];
    await bench.state.addHost('ws://studio:3774', studio);
    await tester.pumpAndSettle();
    final [here, there] = [
      for (final address in [null, 'ws://studio:3774'])
        'News bot (acme-api on ${bench.state.hostNameOf(address)})',
    ];
    confirmDeleteThreads(
      tester.element(find.byType(ActionArea).first),
      bench.state,
      [
        for (final id in ['current', 'before', 'a', 'c']) listed(bench, id),
        bench.state.listedThread('there', studio)!,
      ],
    ).ignore();
    await tester.pumpAndSettle();
    expectOne(
      find.text(
        '$here, release-bot, $there continue in new threads with their '
        'scheduled tasks managed by Liquid. Liquid does not move or recreate '
        'tasks created directly in T3 Code.',
      ),
    );
    expectOne(
      find.textContaining(
        'may still belong to earlier threads of $here, $here',
      ),
    );
    await tap(tester, find.widgetWithText(DangerButton, 'Delete'));
    expect(deleted(bench), hasLength(4));
  });

  testWidgets(
    'a confirmation holds for the agent it named, renamed or not, but '
    'not for another with the same name',
    (tester) async {
      final bench = await show(tester);
      await choose(bench, tester, ['current', 'plain']);
      expectOne(find.text(_current));
      bench.host.agentList = [
        agentOf('other', title: 'News bot', thread: 'current'),
      ];
      await tap(tester, find.widgetWithText(DangerButton, 'Delete'));
      expectOne(find.text(_current));
      expect(deleted(bench), isEmpty);
      bench.host.agentList = [
        agentOf('other', title: 'Morning bot', thread: 'current'),
      ];
      await tap(tester, find.widgetWithText(DangerButton, 'Delete'));
      expect(deleted(bench), hasLength(2));
    },
  );

  testWidgets('ownership is read from the host right before a deletion, and '
      'again once it is confirmed', (tester) async {
    final bench = await show(tester, agent: false);
    bench.host.agentList = [_bot()];
    await choose(bench, tester, ['before', 'plain']);
    expectOne(find.text(_bulkEarlier));
    bench.host.agentList = [
      _bot(thread: 'before', threads: ['before', 'current']),
    ];
    await tap(tester, find.widgetWithText(DangerButton, 'Delete'));
    expectOne(find.text(_current));
    expect(deleted(bench), isEmpty);
    await tap(tester, find.widgetWithText(DangerButton, 'Delete'));
    expect(deleted(bench), hasLength(2));
  });

  for (final ids in [
    ['plain'],
    ['before', 'plain'],
  ]) {
    final many = ids.length > 1;
    final told = many
        ? 'Failed to delete 2 threads. '
        : 'Could not delete the thread: ';
    Future<void> ask(ChatBench bench, WidgetTester tester) =>
        many ? choose(bench, tester, ids) : delete(bench, tester, ids.single);

    testWidgets('nothing of ${ids.length} is deleted when the host cannot '
        'tell its threads', (tester) async {
      final bench = await show(tester);
      bench.host.failures['threads'] = StateError('offline');
      await ask(bench, tester);
      expectNone(find.byType(DangerButton));
      expect(deleted(bench), isEmpty);
      expect(bench.state.notice.value!.text, startsWith(told));
    });
  }

  testWidgets('a host that cannot tell its agents still deletes: at once '
      'without an agent, with the warning for one', (tester) async {
    final bench = await show(tester);
    void fail() => bench.host.failures['agents'] = StateError('offline');
    fail();
    await delete(bench, tester, 'plain');
    expectNone(find.byType(DangerButton));
    expect(deleted(bench), ['delete plain worktree=false']);
    fail();
    await delete(bench, tester, 'before');
    expectOne(find.text(_earlier));
  });

  testWidgets('a host that cannot tell its threads keeps only its own out of '
      'the deletion', (tester) async {
    final bench = await show(tester);
    final studio = FakeAgentHost()
      ..environment = 'env-studio'
      ..threadList = [threadOf('there', title: 'Thread there')];
    await bench.state.addHost('ws://studio:3774', studio);
    await tester.pumpAndSettle();
    studio.failures['threads'] = StateError('offline');
    final threads = [
      listed(bench, 'plain'),
      bench.state.listedThread('there', studio)!,
    ];
    final selection = ThreadSelection()..order = threads;
    addTearDown(selection.dispose);
    threads.forEach(selection.add);
    ThreadsMenu(
      context: tester.element(find.byType(ActionArea).first),
      state: bench.state,
      selection: selection,
      now: DateTime(2026),
    ).actions.last!.onSelected();
    await tester.pumpAndSettle();
    expectNone(find.byType(DangerButton));
    expect(deleted(bench), ['delete plain worktree=false']);
    expect(studio.calls, isNot(contains(startsWith('delete '))));
    expect(
      bench.state.notice.value!.text,
      startsWith('Failed to delete 1 thread. “Thread there”'),
    );
    expect([for (final kept in selection.threads) kept.thread.id], ['there']);
  });

  for (final many in [false, true]) {
    testWidgets('a confirmed deletion of ${many ? 'several' : 'one'} stops '
        'when ownership cannot be read again', (tester) async {
      final bench = await show(tester);
      await (many
          ? choose(bench, tester, ['before', 'plain'])
          : delete(bench, tester, 'before'));
      bench.host.agentList = [
        _bot(thread: 'before', threads: ['before', 'current']),
      ];
      bench.host.failures['threads'] = StateError('offline');
      await tap(tester, find.byType(DangerButton));
      expectNone(find.byType(DangerButton));
      expect(deleted(bench), isEmpty);
      expect(
        bench.state.notice.value!.text,
        startsWith(many ? 'Failed to delete 2' : 'Could not delete'),
      );
    });
  }

  testWidgets('deleting a thread that an agent left for another host always '
      'asks, alone and among others', (tester) async {
    final bench = await show(tester, agent: false);
    bench.host.threadList = [
      threadOf('current'),
      threadOf(
        'before',
        agent: const .new(id: 'agent-9', title: 'News bot', current: false),
      ),
      threadOf('plain'),
    ];
    await delete(bench, tester, 'before');
    expectOne(find.text(_earlier));
    await tap(tester, find.text('Cancel'));
    await choose(bench, tester, ['before', 'plain']);
    expectOne(find.text(_bulkEarlier));
    await tap(tester, find.text('Cancel'));
    expect(deleted(bench), isEmpty);
  });

  testWidgets('an agent near its context limit says that it moves on, until '
      'dismissed, and says so again while the last turn runs', (tester) async {
    final bench = await show(tester, tokens: 699);
    final state = bench.state;
    Future<void> reach(int tokens, RunStatus status) async {
      bench.host.session.contextWindow = .new(tokens: tokens, window: 1000);
      await state.thread.readUsage();
      state.thread.status.value = status;
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 300));
    }

    expectNone(find.text(_soon));
    await reach(700, .running);
    expectOne(find.text(_soon));
    expectOne(find.textContaining('at least 80% full'));
    expectOne(find.textContaining('$_direct stay with this thread'));
    expectOne(bench.composer);
    await tester.tap(find.byTooltip('Dismiss notice'));
    await reach(799, .running);
    expectNone(find.text(_soon));
    await reach(800, .running);
    expectOne(find.text(_now));
    expectOne(find.textContaining('$_direct stay with this thread'));
    expectNone(find.byTooltip('Dismiss notice'));
    expectOne(bench.composer);
    await reach(800, .idle);
    expectNone(find.text(_now));
    expectNone(find.text(_soon));
  });

  for (final (name, open, agent) in [
    ('an earlier thread', 'before', true),
    ('a thread without an agent', 'current', false),
  ]) {
    testWidgets('$name never says that it moves on', (tester) async {
      await show(tester, open: open, agent: agent, tokens: 900);
      expectNone(find.text(_soon));
      expectNone(find.text(_now));
    });
  }

  testWidgets('the new thread says where direct tasks stayed and opens it', (
    tester,
  ) async {
    final bench = await show(
      tester,
      transcript: [
        chatItem(item(11, .userMessage, ended: true, opening: .handoff), 1, ''),
        reply(1, 'Ready.'),
      ],
    );
    expectOne(find.text('$_direct stay with the earlier thread'));
    await tap(tester, find.text('Open earlier thread'));
    expect(bench.host.calls, contains('open before'));
  });

  testWidgets('an earlier thread says that direct tasks may still run there, '
      'with its button below the text when narrow', (tester) async {
    final told = find.text(
      'An earlier thread of News bot. Tasks created directly in T3 Code may '
      'still run here.',
    );
    final button = find.text('Open current thread');
    await show(tester, open: 'before');
    expect(
      tester.getTopLeft(button).dx,
      greaterThan(tester.getTopRight(told).dx),
    );
    final bench = await show(
      tester,
      open: 'before',
      size: const Size(660, 800),
    );
    expect(
      tester.getTopLeft(button).dy,
      greaterThan(tester.getBottomLeft(told).dy),
    );
    await tap(tester, button);
    expect(bench.host.calls, contains('open current'));
  });

  for (final (id, warned) in [
    ('current', true),
    ('before', false),
    ('plain', false),
  ]) {
    testWidgets('moving the $id thread to another host '
        '${warned ? 'says' : 'does not say'} what happens to the tasks of an '
        'agent', (tester) async {
      final bench = await show(tester);
      handoffSession(
        tester.element(find.byType(ActionArea).first),
        bench.state,
        listed(bench, id),
        nameOf: (_) => 'Mac Mini',
      ).ignore();
      await tester.pumpAndSettle();
      (warned ? expectOne : expectNone)(find.text(_moves));
      expectOne(find.text('Cancel'));
      expectOne(find.text('Move to Studio'));
      await tap(tester, find.text('Cancel'));
      expectNone(find.text('Move to Studio'));
      expect(bench.host.calls, isNot(contains(startsWith('handoff start'))));
    });
  }

  const moved = BridgeHandoff(
    state: .departed,
    handoffId: 'handoff-1',
    environmentId: 'env-studio',
    label: 'Studio',
    threadId: 'thread-9',
  );

  for (final (name, left, text) in [
    ('an agent', 'News bot', _mayRun),
    ('a thread without an agent', null, _readOnly),
  ]) {
    testWidgets('the copy that $name left behind says '
        '${left == null ? 'only that it is read-only' : 'what may run'}, '
        'without the other host or an opening message', (tester) async {
      await show(
        tester,
        agent: false,
        handoff: moved,
        left: left,
        transcript: [userMessage(1, 'Go on.'), reply(1, 'Ready.')],
      );
      expectOne(find.text('This thread continues on Studio'));
      expectOne(find.text(text));
      expectOne(find.text('Open on Studio'));
    });
  }

  testWidgets('a thread cannot move before the host has told its threads', (
    tester,
  ) async {
    final bench = await show(tester, agent: false);
    bench.host.agentList = [_bot()];
    final gate = bench.host.gates['threads'] = Completer<void>();
    handoffSession(
      tester.element(find.byType(ActionArea).first),
      bench.state,
      listed(bench, 'current'),
      nameOf: (_) => 'Mac Mini',
    ).ignore();
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 300));
    expectNone(find.text('Move to Studio'));
    gate.complete();
    await tester.pumpAndSettle();
    expectOne(find.text('Move to Studio'));
    expectOne(find.text(_moves));
  });

  testWidgets('a thread cannot move when the host cannot tell its threads', (
    tester,
  ) async {
    final bench = await show(tester);
    bench.host.failures['threads'] = StateError('offline');
    handoffSession(
      tester.element(find.byType(ActionArea).first),
      bench.state,
      listed(bench, 'current'),
      nameOf: (_) => 'Mac Mini',
    ).ignore();
    await tester.pumpAndSettle();
    expectNone(find.text('Move to Studio'));
    expectOne(
      find.descendant(
        of: find.byType(HandoffDialog),
        matching: find.byType(WarningNotice),
      ),
    );
  });

  testWidgets('a notice held on the host an agent left stays there and can '
      'only be dismissed', (tester) async {
    BridgeAgentChange change(
      int id, {
      bool outside = true,
      bool undone = false,
      AgentChangeOutcome? outcome,
    }) => BridgeAgentChange(
      id: id,
      thread: 'current',
      shownIn: 'current',
      applies: false,
      turn: 1,
      kind: outside ? .routineChanged : .name,
      after: outside ? null : 'Scout',
      held: true,
      undone: undone,
      outcome: outcome,
      outsideLiquid: outside,
      createdMs: 1000,
    );
    final bench = await show(
      tester,
      agent: false,
      handoff: moved,
      left: 'News bot',
      changes: [change(1), change(2, outside: false)],
      transcript: [userMessage(1, 'Go on.'), reply(1, 'Ready.')],
    );
    await tester.pumpAndSettle();
    expectOne(
      find.text('Change detected for a scheduled task managed outside Liquid'),
    );
    expectOne(find.text('Held'));
    for (final label in ['Undo', 'Apply', 'Discard']) {
      expectNone(find.text(label));
    }
    bench.host.changeList = [change(1, undone: true, outcome: .dismissed)];
    await tap(tester, find.byKey(const Key('change-1-Dismiss')));
    expect(bench.host.calls, contains('agent undo agent-9 1'));
    expectOne(find.text('Dismissed'));
  });
}
