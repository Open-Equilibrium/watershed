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

import 'card_harness.dart' show recordOpens;
import 'chat_kit.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';
import 'scheduled_tasks_kit.dart';

BridgeAgentChange _change(
  int id,
  BridgeAgentChangeKind kind, {
  String? before,
  String? after,
  BridgeAutomation? routine,
  bool undone = false,
  bool held = false,
}) => BridgeAgentChange(
  id: id,
  thread: 'thread-1',
  turn: 1,
  kind: kind,
  before: before,
  after: after,
  routine: routine,
  undone: undone,
  held: held,
);

final _routine = BridgeAutomation(
  id: 'task-1',
  title: 'Morning news',
  schedule: BridgeSchedule(
    kind: .interval,
    everyMs: 3600000,
    weekdays: const [],
  ),
  enabled: true,
  lastRun: .never,
);

final _row = find.byKey(const Key('agent-agent-news-bot'));
final _agentText = find.byKey(const Key('agent-text'));

void main() {
  setUp(readPlainMarkdown);

  Future<ChatBench> show(
    WidgetTester tester, {
    List<BridgeAgent>? agents,
    List<BridgeThreadSummary> threads = const [],
    List<BridgeTranscriptItem> transcript = const [],
    List<BridgeAgentChange> changes = const [],
    List<BridgeMention> mentions = const [],
    String? open = 'thread-1',
  }) => showChat(
    tester,
    open: open,
    threads: threads,
    transcript: transcript,
    turns: [
      if (transcript.isNotEmpty) turnOf(1, checkpoint: false, startedMs: 1000),
    ],
    prepare: (host) {
      host
        ..agentList = agents ?? [agentOf('news-bot', thread: 'thread-1')]
        ..changeList = changes
        ..mentionList = mentions
        ..instructionsText = '# news-bot\n\nRead the feeds.\n';
      host.session
        ..automationList = [_routine]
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
    expectOne(find.textContaining('next '));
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
    chat.host.scheduledTaskList = [
      scheduledTaskOf('other', 'Digest'),
      scheduledTaskOf('task-1', 'Morning news'),
    ];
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

  testWidgets('a thread opened from its agent shows the agent’s permissions', (
    tester,
  ) async {
    final chat = await show(tester, open: null);
    final state = chat.state;
    expect(
      state.defaultPermissionsFor(state.thread.startRoot.value),
      isNot(BridgePermissions.supervised),
      reason: 'the agent must differ from the new-thread default',
    );
    await state.agents.show(state.agents.list.value.single);
    await tester.pumpAndSettle();
    expect(state.thread.permissions.value, BridgePermissions.supervised);
  });

  testWidgets('removing an agent asks first, then removes it and says where '
      'its memory stays', (tester) async {
    final chat = await show(tester);
    await rightClick(tester, _row);
    await tap(tester, find.text('Remove agent…'));
    expectOne(find.text('Remove agent “news-bot”?'));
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
    const saved = BridgeAgentChangeKind.instructions;
    const added = BridgeAgentChangeKind.routineAdded;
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
        _change(6, added, routine: _routine, held: true, undone: true),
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
    expect(chat.actions, contains('run automation task-1'));
    for (final (id, name, call) in [
      (3, 'Undo', 'agent undo agent-news-bot 3'),
      (5, 'Apply', 'agent apply agent-news-bot 5'),
      (5, 'Discard', 'agent undo agent-news-bot 5'),
    ]) {
      await tap(tester, action(id, name));
      expect(chat.host.calls, contains(call));
    }
  });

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
}
