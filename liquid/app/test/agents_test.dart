import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/format.dart';
import 'package:liquid/src/agent/agent_chat.dart';
import 'package:liquid/src/agent/mention_menu.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/menu.dart';
import 'package:liquid/src/reveal_file.dart' show revealLabel;
import 'package:liquid/src/rust/api/agents.dart';
import 'package:liquid/src/rust/api/details.dart';
import 'package:liquid/src/rust/api/session.dart';
import 'package:liquid/src/rust/api/thread.dart';
import 'package:liquid/src/rust/third_party/meta_harness_core.dart';

import 'package:liquid/src/session/session_state.dart' show ThreadActions;

import 'card_harness.dart' show recordOpens;
import 'chat_kit.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';
import 'scheduled_tasks_kit.dart';

BridgeAgentChange _change(
  int id,
  AgentChangeKind kind, {
  String? before,
  String? after,
  BridgeAutomation? routine,
  bool undone = false,
  bool held = false,
  bool outsideLiquid = false,
  int? turn = 1,
  int createdMs = 1000,
  String thread = 'thread-1',
  String shownIn = 'thread-1',
  bool? applies,
  AgentChangeOutcome? outcome,
}) => BridgeAgentChange(
  id: id,
  thread: thread,
  shownIn: shownIn,
  applies: applies ?? held && !undone && !outsideLiquid,
  turn: turn,
  createdMs: createdMs,
  kind: kind,
  before: before,
  after: after,
  routine: routine,
  undone: undone,
  outcome: outcome,
  held: held,
  outsideLiquid: outsideLiquid,
);

const _born = '2026-01-01T00:00:00.000Z';

BridgeAutomation _routineOf(String createdAt) => BridgeAutomation(
  id: 'task-1',
  createdAt: createdAt,
  title: 'Morning news',
  schedule: BridgeSchedule(
    kind: .interval,
    everyMs: 3600000,
    weekdays: const [],
  ),
  enabled: true,
  lastRun: .never,
);

final _routine = _routineOf(_born);

final _row = find.byKey(const Key('agent-agent-news-bot'));
final _agentText = find.byKey(const Key('agent-text'));

void main() {
  setUp(readPlainMarkdown);

  Future<ChatBench> show(
    WidgetTester tester, {
    List<BridgeAgent>? agents,
    List<BridgeThreadSummary> threads = const [],
    List<BridgeTranscriptItem> transcript = const [],
    List<BridgeTurn>? turns,
    List<BridgeAgentChange> changes = const [],
    List<BridgeMention> mentions = const [],
    List<BridgeAutomation>? automations,
    String? open = 'thread-1',
  }) => showChat(
    tester,
    open: open,
    threads: threads,
    transcript: transcript,
    turns:
        turns ??
        [
          if (transcript.isNotEmpty)
            turnOf(1, checkpoint: false, startedMs: 1000),
        ],
    prepare: (host) {
      host
        ..agentList = agents ?? [agentOf('news-bot', thread: 'thread-1')]
        ..changeList = changes
        ..mentionList = mentions
        ..instructionsText = '# news-bot\n\nRead the feeds.\n';
      host.session
        ..automationList = automations ?? [_routine]
        ..sessionTitle = 'Session';
    },
  );

  Future<void> rightClick(WidgetTester tester, Finder finder) async {
    await tester.tap(finder, buttons: kSecondaryButton);
    await tester.pumpAndSettle();
  }

  Future<void> pickMoneyIcon(WidgetTester tester) async {
    await tester.enterText(find.byKey(const Key('icon search')), 'mon');
    await tester.pumpAndSettle();
    await tap(tester, find.text('💰').last);
  }

  Finder inMentions(String text) =>
      find.descendant(of: find.byType(MentionMenu), matching: find.text(text));

  testWidgets('an agent shows its display name, never its slug, with its icon '
      'or the whole first character of its name', (tester) async {
    final chat = await show(
      tester,
      agents: [
        agentOf('agent-3f2a', title: 'Avalon', icon: '🗞️', thread: 'thread-2'),
        agentOf('ops', title: '👍🏽 Ops', thread: 'thread-3'),
      ],
    );
    expectOne(find.text('Avalon'));
    expectNone(find.text('agent-3f2a'));
    expectOne(find.text('🗞️'));
    expectNone(find.text('A'));
    expectOne(find.text('👍🏽'));
    await chat.type('@Ops');
    expectOne(inMentions('👍🏽'));
  });

  testWidgets('agents are listed above the threads, and their threads only '
      'there', (tester) async {
    final today = DateTime.now();
    var chat = await show(
      tester,
      open: null,
      agents: [
        agentOf(
          'news-bot',
          thread: 'thread-2',
          threads: ['thread-2', 'thread-0'],
          nextRunMs: DateTime(
            today.year,
            today.month,
            today.day,
            12,
          ).millisecondsSinceEpoch,
        ),
      ],
      threads: [
        threadOf('thread-2', title: 'news-bot'),
        threadOf('thread-0', title: 'news-bot earlier'),
        threadOf('thread-9', title: 'Fix the move dialog'),
      ],
    );
    expect(
      tester.getTopLeft(find.text('Agents')).dy,
      lessThan(tester.getTopLeft(find.text('Threads')).dy),
    );
    const tip = 'Next task created in Liquid. Others may run sooner.';
    expectOne(find.text('Liquid 12:00'));
    expectOne(find.byTooltip(tip));
    expect(tester.getSemantics(find.byTooltip(tip)), isSemantics(tooltip: tip));
    Focus.of(tester.element(find.text('Liquid 12:00'))).requestFocus();
    await tester.pumpAndSettle();
    expectOne(find.text(tip));
    expectNone(find.textContaining('next '));
    expectNone(find.text('news-bot earlier'));
    expectOne(find.text('Fix the move dialog'));
    await tap(tester, find.text('news-bot'));
    expect(chat.host.calls, contains('open thread-2'));

    chat = await show(
      tester,
      agents: [
        agentOf(
          'news-bot',
          thread: 'thread-2',
          threads: ['thread-2', 'thread-1'],
        ),
      ],
    );
    expectOne(find.textContaining('An earlier thread of news-bot'));
    expectNone(chat.composer);
    await tap(tester, find.text('Open current thread'));
    expect(chat.host.calls, contains('open thread-2'));
  });

  testWidgets('a routine run says when it started in the chosen time format', (
    tester,
  ) async {
    clockIs24Hour = false;
    addTearDown(() => clockIs24Hour = true);
    await show(
      tester,
      transcript: [
        chatItem(
          item(11, .userMessage, ended: true, routine: 'task-1'),
          1,
          'Read the feeds.',
        ),
      ],
    );
    final started = formatClock(.fromMillisecondsSinceEpoch(1000));
    expectOne(find.textContaining('Morning news · '));
    expectOne(find.textContaining(started));
  });

  testWidgets('a message a routine sent opens that routine in its settings', (
    tester,
  ) async {
    final chat = await show(
      tester,
      transcript: [
        userMessage(1, 'What is new?'),
        chatItem(
          item(12, .userMessage, ended: true, routine: 'task-1'),
          1,
          'Look for releases.',
        ),
      ],
    );
    chat.host.taskNews.add([
      scheduledTaskOf('other', 'Digest'),
      scheduledTaskOf('task-1', 'Morning news'),
    ]);
    expectOne(find.text('Open automation'));
    await chat.hover(find.text('Look for releases.'));
    await tap(tester, find.text('Open automation'));
    expectOne(find.text('Edit task'));
    expectOne(
      find.widgetWithText(TextField, 'Read the feeds of Morning news.'),
    );
  });

  testWidgets('a change to the open agent shows at once in the card and the '
      'header, whenever the thread learns its title', (tester) async {
    final chat = await show(
      tester,
      agents: [agentOf('news-bot', named: false, thread: 'thread-1')],
    );
    expectOne(find.text('Not named yet'));
    chat.host
      ..agentList = [agentOf('news-bot', title: 'Avalon', thread: 'thread-1')]
      ..instructionsText = '# Avalon\n\nSummarize the news.\n';
    await chat.emit(.agentChanged);
    expectNone(find.text('Not named yet'));
    expectOne(find.text('Summarize the news.'));
    expectOne(chat.inHeader('Session'));

    chat.session.sessionTitle = 'Avalon';
    await chat.emit(.threadChanged);
    expectOne(chat.inHeader('Avalon'));
    expectNone(chat.inHeader('Session'));
  });

  testWidgets('an agent adopted or named in the background shows once it is '
      'announced', (tester) async {
    final chat = await show(tester, agents: const []);
    await chat.open('thread-2');
    chat.host.agentList = [agentOf('news-bot', thread: 'thread-2')];
    chat.host.announceAgentChange();
    await tester.pumpAndSettle();
    expectOne(find.text('Read the feeds.'));

    await chat.open('thread-3');
    chat.host.agentList = [
      agentOf('news-bot', title: 'Avalon', thread: 'thread-2'),
    ];
    await chat.emit(.agentChanged);
    expectOne(find.text('Avalon'));
  });

  testWidgets('opening a restricted agent leaves its thread blocked', (
    tester,
  ) async {
    final chat = await show(tester, open: null);
    final state = chat.state;
    chat.session.mode = .supervised;
    await state.agents.show(state.agents.list.value.single);
    await tester.pumpAndSettle();
    expect(state.thread.restricted.value, isTrue);
    expect(await state.thread.send('Go'), isFalse);
  });

  testWidgets('removing an agent asks first, then removes it and says where '
      'its memory stays', (tester) async {
    final chat = await show(tester);
    await rightClick(tester, _row);
    await tap(tester, find.text('Remove agent…'));
    expectOne(find.text('Remove agent “news-bot”?'));
    expectOne(
      find.text(
        'Only its scheduled tasks managed by Liquid end. Tasks created '
        'directly in T3 Code may continue. Its memory folder stays on the '
        'agent host, and its threads stay in the list of threads.',
      ),
    );
    expect(chat.host.calls, isNot(contains('agent remove agent-news-bot')));
    await tap(tester, find.text('Remove agent'));
    expect(chat.host.calls, contains('agent remove agent-news-bot'));
    expect(
      chat.state.notice.value?.text,
      'Removed news-bot; its memory stays in /home/agents/news-bot/memory.',
    );
  });

  testWidgets('the row menu opens beside the row, also over the New agent '
      'page, and Escape or a click elsewhere closes it', (tester) async {
    await show(tester);
    await tap(tester, find.byKey(const Key('new-agent')));
    await rightClick(tester, _row);
    expect(tester.getTopLeft(find.byType(Menu)), tester.getCenter(_row));
    await tester.sendKeyEvent(.escape);
    await tester.pumpAndSettle();
    expectNone(find.text('Rename…'));
    await rightClick(tester, _row);
    await tester.tapAt(const Offset(380, 760));
    await tester.pumpAndSettle();
    expectNone(find.text('Rename…'));
  });

  testWidgets(
    'the row menu and the card rename the agent and change its icon',
    (tester) async {
      String update(String change) =>
          'agent update agent-news-bot $change model=null permissions=null';
      var chat = await show(tester);
      await tap(tester, find.text('Rename'));
      await tester.enterText(_agentText, 'morning-news');
      await tap(tester, find.text('Rename').last);
      expect(chat.host.calls, contains(update('rename=morning-news')));
      await tap(tester, find.byKey(const Key('agent icon')));
      await pickMoneyIcon(tester);
      expect(chat.host.calls, contains(update('rename=null icon=💰')));

      chat = await show(tester);
      await rightClick(tester, _row);
      await tap(tester, find.text('Rename…'));
      await tester.enterText(_agentText, ' Avalon  ');
      await tap(tester, find.text('Rename').last);
      expect(chat.host.calls, contains(update('rename=Avalon')));
      await rightClick(tester, _row);
      await tap(tester, find.text('Change icon…'));
      await pickMoneyIcon(tester);
      expect(chat.host.calls, contains(update('rename=null icon=💰')));
    },
  );

  testWidgets('the card shows the agent’s memory in the file manager', (
    tester,
  ) async {
    final opened = recordOpens();
    await show(tester);
    await tap(tester, find.text(revealLabel));
    expect(opened, ['/home/agents/agent-news-bot/memory']);
  });

  testWidgets('the card’s Instructions row saves the text it changes, or says '
      'why it cannot be read', (tester) async {
    final chat = await show(tester);
    await tap(tester, find.text('Instructions'));
    expect(
      tester.widget<TextField>(_agentText).controller!.text,
      contains('Read the feeds.'),
    );
    const changed = '# news-bot\n\nSummarize the feeds.\n';
    await tester.enterText(_agentText, changed);
    await tap(tester, find.text('Save'));
    expect(chat.host.instructionsText, changed);

    chat.host.instructionsError = 'unreadable';
    await tap(tester, find.text('Instructions'));
    expectOne(find.textContaining('Could not read the instructions'));
    expectOne(find.text('Cancel'));
    expectNone(find.byType(LoadingRow));
  });

  testWidgets('the card adds a webhook routine and shows its address', (
    tester,
  ) async {
    final chat = await show(tester);
    await tap(tester, find.byKey(const Key('add-routine')));
    await tap(tester, find.text('Webhook'));
    await tester.enterText(
      find.byKey(const Key('routine-prompt')),
      'A feed sent: {{body}}',
    );
    expectOne(find.textContaining('Waits for the current turn to finish'));
    await tap(tester, find.text('Steer or start'));
    expectOne(find.textContaining('Steers the current turn when it can'));
    chat.host.failures['agentRoutineAdd'] = 'The connection closed.';
    await tap(tester, find.byKey(const Key('routine-add')));
    await tap(tester, find.byKey(const Key('routine-add')));
    expect(
      chat.host.calls,
      contains(
        'agent routine agent-news-bot A feed sent: {{body}} webhook '
        'steerOrStart',
      ),
    );
    expectOne(find.text('http://127.0.0.1:3773/api/hooks/task-9/secret'));
    expect(chat.host.taskIds, [isNotEmpty, chat.host.taskIds.first]);
  });

  testWidgets('an agent’s changes show after its turn with undo and run now, '
      'and a held change waits until it is applied or discarded', (
    tester,
  ) async {
    const saved = AgentChangeKind.instructions;
    const added = AgentChangeKind.routineAdded;
    Finder action(int id, String name) => find.byKey(Key('change-$id-$name'));
    final chat = await show(
      tester,
      transcript: [userMessage(1, 'Read our feeds.'), reply(1, 'Done.')],
      changes: [
        _change(1, .name, after: 'news-bot'),
        _change(2, saved, before: '', after: '# news-bot\n\nRead the feeds.\n'),
        _change(3, added, routine: _routine),
        _change(4, saved, undone: true),
        _change(
          5,
          saved,
          before: '# a\n',
          after: '# a\n\nTwice.\n',
          held: true,
        ),
        _change(
          6,
          added,
          routine: _routine,
          held: true,
          undone: true,
          outcome: .discarded,
        ),
      ],
    );
    for (final text in [
      'Named itself news-bot',
      'Instructions saved · 3 lines',
      'Undone',
      'Waiting for you · Instructions saved · 3 lines',
      'Discarded',
    ]) {
      expectOne(find.text(text));
    }
    expect(
      find.text('Routine added: Morning news · Every 60 min'),
      findsNWidgets(2),
    );
    expectNone(action(1, 'Undo'));
    expectNone(action(6, 'Run now'));
    await tap(tester, action(3, 'Run now'));
    expect(chat.actions, contains('run automation task-1 $_born'));
    for (final (id, name, call) in [
      (3, 'Undo', 'agent undo agent-news-bot 3'),
      (5, 'Apply', 'agent apply agent-news-bot 5'),
      (5, 'Discard', 'agent undo agent-news-bot 5'),
    ]) {
      await tap(tester, action(id, name));
      expect(chat.host.calls, contains(call));
    }
  });

  testWidgets('an old card never runs a later task with the same ID, nor one '
      'of another thread', (tester) async {
    const later = '2026-02-02T00:00:00.000Z';
    final chat = await show(
      tester,
      transcript: [userMessage(1, 'Read our feeds.'), reply(1, 'Done.')],
      changes: [
        _change(1, .routineAdded, routine: _routine),
        _change(2, .routineAdded, routine: _routineOf(later)),
        _change(
          3,
          .routineAdded,
          thread: 'thread-0',
          routine: _routineOf(later),
        ),
      ],
      automations: [_routineOf(later)],
    );
    expectNone(find.byKey(const Key('change-1-Run now')));
    expectOne(find.byKey(const Key('change-1-Undo')));
    expectNone(find.byKey(const Key('change-3-Run now')));
    await tap(tester, find.byKey(const Key('change-2-Run now')));
    expect(chat.actions, ['run automation task-1 $later']);
  });

  testWidgets('a held change of an earlier thread waits in the thread it is '
      'shown in, whatever its turn', (tester) async {
    BridgeAgentChange held(int id, String shownIn, int turn) => _change(
      id,
      .instructions,
      thread: 'thread-0',
      shownIn: shownIn,
      turn: turn,
      before: '# a\n',
      after: '# a\n\nTwice.\n',
      held: true,
    );
    final chat = await show(
      tester,
      transcript: [userMessage(1, 'Read our feeds.'), reply(1, 'Done.')],
      changes: [
        held(1, 'thread-1', 1),
        held(7, 'thread-1', 7),
        held(8, 'thread-0', 1),
        _change(
          9,
          .instructions,
          shownIn: 'thread-2',
          before: '# a\n',
          after: '# b\n',
          held: true,
        ),
      ],
    );
    expect(
      find.text('Waiting for you · Instructions saved · 3 lines'),
      findsNWidgets(2),
    );
    expectNone(find.byKey(const Key('change-8-Apply')));
    expectNone(find.byKey(const Key('change-9-Apply')));
    for (final id in [1, 7]) {
      await tap(tester, find.byKey(Key('change-$id-Apply')));
      expect(chat.host.calls, contains('agent apply agent-news-bot $id'));
    }
  });

  testWidgets('a held change that can no longer be applied is only discarded', (
    tester,
  ) async {
    final chat = await show(
      tester,
      transcript: [userMessage(1, 'Read our feeds.'), reply(1, 'Done.')],
      changes: [
        _change(
          1,
          .instructions,
          before: '# a\n',
          after: '# b\n',
          held: true,
          applies: false,
        ),
      ],
    );
    expectOne(find.text('Waiting for you · Instructions saved · 1 lines'));
    expectNone(find.text('Apply'));
    expectNone(find.text('Dismiss'));
    expectNone(find.text('Cannot be applied without Full Access.'));
    await tap(tester, find.byKey(const Key('change-1-Discard')));
    expect(chat.host.calls, contains('agent undo agent-news-bot 1'));
  });

  testWidgets(
    'Undo is offered for a rewritten routine only when it is known to '
    'have Full Access',
    (tester) async {
      const auto = '{"runtimeMode":"auto"}';
      final cases = <(AgentChangeKind, String?, String?, bool)>[
        (.routineChanged, auto, '{"runtimeMode":"full-access"}', true),
        (.routineChanged, '{"runtimeMode":"full-access"}', auto, false),
        (.routineChanged, null, '{"title":"News"}', false),
        (.routineChanged, null, '{"runtimeMode":7}', false),
        (.routineChanged, null, '["full-access"]', false),
        (.routineChanged, null, 'not readable', false),
        (.routineChanged, null, null, false),
        (.routineAdded, null, auto, true),
        (.routineRemoved, auto, null, true),
        (.instructions, null, 'Read.', true),
      ];
      await show(
        tester,
        transcript: [userMessage(1, 'Read our feeds.'), reply(1, 'Done.')],
        changes: [
          for (final (id, (kind, before, after, _)) in cases.indexed)
            _change(id, kind, before: before, after: after, routine: _routine),
        ],
      );
      expect(tester.takeException(), isNull);
      for (final (id, (_, _, _, offered)) in cases.indexed) {
        expect(
          find.byKey(Key('change-$id-Undo')).evaluate(),
          hasLength(offered ? 1 : 0),
          reason: 'change $id',
        );
      }
    },
  );

  testWidgets('without Full Access a held change is only discarded, and an '
      'effective one offers neither Undo nor Run now', (tester) async {
    final chat = await show(
      tester,
      agents: [agentOf('news-bot', thread: 'thread-1', permissions: .auto)],
      transcript: [userMessage(1, 'Read our feeds.'), reply(1, 'Done.')],
      changes: [
        _change(1, .routineAdded, routine: _routine, held: true),
        _change(2, .routineAdded, routine: _routine),
        _change(3, .routineChanged, held: true, outsideLiquid: true),
      ],
    );
    expectOne(find.text('Cannot be applied without Full Access.'));
    for (final (id, label) in [
      (1, 'Apply'),
      (1, 'Dismiss'),
      (2, 'Undo'),
      (2, 'Run now'),
      (3, 'Discard'),
    ]) {
      expectNone(find.byKey(Key('change-$id-$label')));
    }
    expectOne(find.byKey(const Key('change-3-Dismiss')));
    chat.host.changeList = [
      _change(
        1,
        .routineAdded,
        routine: _routine,
        held: true,
        undone: true,
        outcome: .discarded,
      ),
    ];
    await tap(tester, find.byKey(const Key('change-1-Discard')));
    expect(chat.host.calls.where((call) => call.startsWith('agent')), [
      'agent undo agent-news-bot 1',
    ]);
    expectOne(find.text('Discarded'));
    expectNone(find.text('Cannot be applied without Full Access.'));
  });

  testWidgets('a scheduled task outside Liquid changes without details, and '
      'only a held change can be dismissed', (tester) async {
    const text = 'Change detected for a scheduled task managed outside Liquid';
    BridgeAgentChange notice(
      int id, {
      bool held = false,
      bool undone = false,
    }) => _change(
      id,
      .routineChanged,
      held: held,
      undone: undone,
      outcome: undone ? .dismissed : null,
      outsideLiquid: true,
    );
    final dismiss = find.byKey(const Key('change-2-Dismiss'));
    final chat = await show(
      tester,
      transcript: [userMessage(1, 'Read our feeds.'), reply(1, 'Done.')],
      changes: [notice(1), notice(2, held: true)],
    );
    expect(find.text(text), findsNWidgets(2));
    expect(
      tester.getSemantics(find.text(text).first),
      isSemantics(isLiveRegion: true),
    );
    expectOne(find.text('Held'));
    for (final label in ['Undo', 'Apply', 'Run now', 'Discard']) {
      expectNone(find.text(label));
    }

    chat.host.failures['agentUndo'] = 'The connection closed.';
    await tap(tester, dismiss);
    expect(chat.state.notice.value!.text, contains('The connection closed.'));
    expectOne(find.text('Held'));

    chat.host.changeList = [notice(1), notice(2, held: true, undone: true)];
    Focus.of(tester.element(find.text('Dismiss'))).requestFocus();
    await tester.pump();
    await tester.sendKeyEvent(.enter);
    await tester.pumpAndSettle();
    expect(
      chat.host.calls.where((call) => call == 'agent undo agent-news-bot 2'),
      hasLength(1),
    );
    expectNone(dismiss);
    expectNone(find.text('Held'));
    expectOne(find.text('Dismissed'));
    expect(
      Focus.of(tester.element(find.text('Dismissed'))).hasPrimaryFocus,
      isTrue,
    );
  });

  testWidgets('a notice of a task outside Liquid offers it for review, and '
      'only the person’s choice takes it over', (tester) async {
    final chat = await show(
      tester,
      transcript: [userMessage(1, 'Read our feeds.'), reply(1, 'Done.')],
      changes: [_change(1, .routineChanged, outsideLiquid: true)],
    );
    final review = find.byKey(const Key('change-1-Review'));
    await tap(tester, review);
    expectNone(find.byType(ActionDialog));
    expect(
      chat.state.notice.value!.text,
      'This thread has no scheduled task outside Liquid now.',
    );

    chat.host.outsideList = [
      BridgeArrivedRoutine(
        routine: _routine,
        prompt: 'Read the feeds.',
        permissions: .fullAccess,
        came: false,
        starts: false,
        proposed: false,
        version: 'v1',
      ),
    ];
    Iterable<String> taken() =>
        chat.host.calls.where((call) => call.startsWith('take over'));
    await tap(tester, review);
    expectOne(find.text('Manage scheduled tasks from outside Liquid?'));
    expectOne(find.textContaining('Liquid has no record of creating them'));
    expectNone(find.textContaining('came with'));
    await tap(tester, find.text('Cancel'));
    expect(taken(), isEmpty);

    await tap(tester, review);
    await tap(tester, find.byKey(Key('arrived-${_routine.id}')));
    await tap(tester, find.text('Manage 1 routine'));
    expect(taken(), [
      'take over agent-news-bot '
          '${_routine.id}|${_routine.createdAt}|v1',
    ]);
    expectNone(find.byType(ActionDialog));
  });

  for (final outside in [false, true]) {
    for (final (outcome, says) in const [
      (AgentChangeOutcome.dismissed, 'Dismissed'),
      (AgentChangeOutcome.discarded, 'Discarded'),
      (null, 'No longer waiting'),
    ]) {
      testWidgets('a closed review of a task ${outside ? 'outside' : 'in'} '
          'Liquid with the choice ${outcome?.name} says “$says”', (
        tester,
      ) async {
        await show(
          tester,
          transcript: [userMessage(1, 'Read our feeds.'), reply(1, 'Done.')],
          changes: [
            _change(
              1,
              .routineChanged,
              routine: outside ? null : _routine,
              held: true,
              undone: true,
              outsideLiquid: outside,
              outcome: outcome,
            ),
          ],
        );
        expectOne(find.text(says));
        for (final other in [
          'Dismissed',
          'Discarded',
          'No longer waiting',
          'Undone',
          'Held',
        ]) {
          if (other != says) expectNone(find.text(other));
        }
      });
    }
  }

  testWidgets('a message starting with an agent goes to that agent, by its '
      'slug, and its answer shows under the agent’s current title', (
    tester,
  ) async {
    final chat = await show(
      tester,
      agents: [agentOf('news-bot', title: 'Morning Desk', thread: 'thread-7')],
      transcript: [userMessage(1, 'Fix the move dialog.')],
      mentions: [
        BridgeMention(
          agent: 'agent-news-bot',
          name: 'news-bot',
          title: 'Morning Desk',
          icon: '',
          thread: 'thread-7',
          message: 'msg-1',
          text: 'is main green?',
          createdMs: 2000,
          answered: true,
          answer: 'Yes, CI passed at 10:12.',
        ),
      ],
    );
    Finder inBlock(String text) => find.descendant(
      of: find.byType(MentionBlock),
      matching: find.text(text),
    );
    expectOne(inBlock('@news-bot is main green?'));
    expectOne(inBlock('Morning Desk'));
    expectOne(inBlock('Yes, CI passed at 10:12.'));

    chat.host.agentList = [
      agentOf('news-bot', title: 'Avalon', thread: 'thread-7'),
    ];
    chat.host.announceAgentChange();
    await tester.pumpAndSettle();
    expectOne(inBlock('Avalon'));
    expectNone(inBlock('Morning Desk'));

    await chat.type('@new');
    expectOne(find.byType(MentionMenu));
    await chat.enter('@news-bot');
    final sent = await chat.state.thread.send(
      '@news-bot read this',
      threads: const [
        BridgeThreadReference(
          environment: 'local',
          thread: 'thread-2',
          title: 'Side chat',
        ),
      ],
    );
    expect(sent, isFalse);
    expect(
      chat.state.notice.value?.text,
      contains('Side chats do not go to another agent'),
    );
    expect(chat.host.calls, isNot(contains(startsWith('agent mention '))));
    await chat.enter('@news-bot did the nightly pass?');
    expect(
      chat.host.calls,
      contains('agent mention agent-news-bot thread-1 did the nightly pass?'),
    );
    expect(chat.actions, isNot(contains(startsWith('send'))));
  });

  testWidgets('agents that share a display name are told apart by their slugs, '
      'and another thread closes the picker', (tester) async {
    final chat = await show(
      tester,
      agents: [
        agentOf('news-bot', title: 'Avalon', thread: 'thread-2'),
        agentOf('morning-desk', title: 'Avalon', thread: 'thread-3'),
      ],
    );
    await chat.type('@Avalon');
    expect(inMentions('Avalon'), findsNWidgets(2));
    expectOne(inMentions('news-bot'));
    await chat.type('@morning');
    expectOne(inMentions('morning-desk'));
    expectNone(inMentions('news-bot'));
    await chat.open('thread-4');
    expectNone(find.byType(MentionMenu));
    expect(chat.draft.text, isEmpty);
  });

  testWidgets('a change outside any turn is told when it happened, apart from '
      'the changes of the turns', (tester) async {
    final turns = [
      for (final (number, started) in [(1, 1000), (2, 3000)])
        turnOf(number, checkpoint: false, startedMs: started),
    ];
    BridgeAgentChange between(int id, int createdMs) => _change(
      id,
      .routineRemoved,
      outsideLiquid: true,
      turn: null,
      createdMs: createdMs,
    );
    await show(
      tester,
      transcript: [
        for (final number in [1, 2]) ...[
          userMessage(number, 'Ask $number'),
          reply(number, 'Answer $number'),
        ],
      ],
      turns: turns,
      changes: [between(1, 500), between(2, 2000), between(3, 4000)],
    );
    double top(Finder found) => tester.getTopLeft(found).dy;
    final next = top(find.text('Ask 2'));
    for (final (id, before) in [(1, true), (2, true), (3, false)]) {
      final line = find.byKey(ValueKey(id));
      expectOne(line);
      expect(top(line) < next, before);
      expectNone(
        find.descendant(of: find.byType(AgentTurnLines), matching: line),
      );
    }
  });
}
