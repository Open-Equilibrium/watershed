import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/services.dart';
import 'package:flutter_rust_bridge/flutter_rust_bridge_for_generated.dart'
    show Int64List;
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/agent_chat.dart';
import 'package:liquid/src/agent/mention_menu.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/agent/session_card_rows.dart';
import 'package:liquid/src/agent/shell.dart';
import 'package:liquid/src/diff/diff_model.dart';
import 'package:liquid/src/menu.dart';
import 'package:liquid/src/rust/api/agents.dart';
import 'package:liquid/src/rust/api/details.dart';
import 'package:liquid/src/rust/api/events.dart';
import 'package:liquid/src/rust/api/git.dart';
import 'package:liquid/src/rust/api/session.dart';
import 'package:liquid/src/rust/api/thread.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/theme/icons.dart';
import 'package:liquid/src/theme/theme.dart';
import 'package:liquid/src/theme/tokens.g.dart';

import 'package:liquid/src/workspace/markdown_view.dart';
import 'package:liquid/src/workspace/section/section_editor.dart';
import 'package:liquid/src/workspace/workspace_state.dart';
import 'package:liquid/src/workspace/workspace_switcher.dart';

import 'fake_backend.dart';
import 'fake_workspace.dart';
import 'focus_kit.dart';

BridgeAgentChange changeOf(
  int id,
  BridgeAgentChangeKind kind, {
  int turn = 1,
  String thread = 'thread-1',
  String? before,
  String? after,
  BridgeAutomation? routine,
  bool undone = false,
  bool held = false,
}) => BridgeAgentChange(
  id: id,
  thread: thread,
  turn: turn,
  kind: kind,
  before: before,
  after: after,
  routine: routine,
  undone: undone,
  held: held,
);

BridgeAutomation routineOf(String id, String title) => BridgeAutomation(
  id: id,
  title: title,
  schedule: BridgeSchedule(
    kind: BridgeScheduleKind.interval,
    everyMs: 3600000,
    weekdays: Int64List(0),
  ),
  enabled: true,
  lastRun: BridgeRunStatus.never,
);

Future<void> typeInComposer(WidgetTester tester, String text) async {
  await tester.enterText(find.byKey(const Key('composer')), text);
  await tester.pumpAndSettle();
}

String composerText(WidgetTester tester) => tester
    .widget<TextField>(find.byKey(const Key('composer')))
    .controller!
    .text;

Rect iconRect(WidgetTester tester, Finder glyph) => tester.getRect(
  find.ancestor(of: glyph, matching: find.byType(Container)).first,
);

Color? circleColor(WidgetTester tester, Finder glyph) =>
    (tester
                .widget<Container>(
                  find
                      .ancestor(of: glyph, matching: find.byType(Container))
                      .first,
                )
                .decoration!
            as BoxDecoration)
        .color;

Future<void> pressMetaOption(
  WidgetTester tester,
  LogicalKeyboardKey key,
) async {
  await tester.sendKeyDownEvent(LogicalKeyboardKey.metaLeft);
  await tester.sendKeyDownEvent(LogicalKeyboardKey.altLeft);
  await tester.sendKeyEvent(key);
  await tester.sendKeyUpEvent(LogicalKeyboardKey.altLeft);
  await tester.sendKeyUpEvent(LogicalKeyboardKey.metaLeft);
  await tester.pumpAndSettle();
}

void main() {
  setUp(() {
    SectionMarkdown.read = plainMarkdown;
    ChatMarkdown.read = (text) => plainMarkdown(text, true);
  });

  late FakeAgentHost project;

  Future<SessionState> show(
    WidgetTester tester, {
    List<BridgeAgent> agents = const [],
    List<BridgeThreadSummary> threads = const [],
    List<BridgeTranscriptItem> transcript = const [],
    List<BridgeTurn> turns = const [],
    List<BridgeAgentChange> changes = const [],
    List<BridgeMention> mentions = const [],
    List<BridgeAutomation> automations = const [],
    String? open = 'thread-1',
    WorkspaceState? workspace,
  }) async {
    await tester.binding.setSurfaceSize(const Size(1600, 900));
    project = FakeAgentHost()
      ..agentList = agents
      ..threadList = threads
      ..changeList = changes
      ..mentionList = mentions
      ..instructionsText = '# news-bot\n\nRead the feeds.\n';
    project.session
      ..current = snapshotOf(transcript: transcript, turns: turns)
      ..turnList = turns
      ..automationList = automations
      ..chosen = choiceOf('gpt-6.1');
    final state = SessionState(project)..chooseStartRoot(acmeRoot);
    await state.loadStart();
    if (open != null) await state.openThread(open, root: acmeRoot);
    await pumpApp(
      tester,
      AgentShell(state: state, workspace: workspace, parseDiff: parsePatch),
    );
    return state;
  }

  Future<Completer<void>> createAgent(
    WidgetTester tester, {
    bool gated = false,
    String? failure,
  }) async {
    await tap(tester, find.byKey(const Key('new-agent')));
    final creating = Completer<void>();
    if (gated) project.gates['agentStart'] = creating;
    if (failure != null) project.failures['agentStart'] = failure;
    await typeInComposer(tester, 'Triage new issues.');
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
    return creating;
  }

  testWidgets('an agent shows its display name, not its slug, and no earlier '
      'name', (tester) async {
    await show(
      tester,
      open: null,
      agents: [agentOf('agent-3f2a', title: 'Avalon', thread: 'thread-2')],
    );
    expectOne(find.text('Avalon'));
    expectNone(find.text('agent-3f2a'));
  });

  testWidgets('an agent with an icon shows it in place of its initial', (
    tester,
  ) async {
    await show(
      tester,
      open: null,
      agents: [agentOf('news-bot', title: 'Avalon', icon: '🗞️')],
    );
    expectOne(find.text('🗞️'));
    expectNone(find.text('A'));
  });

  testWidgets('an agent with an emoji shows it at 12 px on the accent-subtle '
      'circle in the agent list', (tester) async {
    await show(
      tester,
      open: null,
      agents: [agentOf('news-bot', title: 'Avalon', icon: '🗞️')],
    );
    final glyph = find.text('🗞️');
    expectOne(glyph);
    expect(tester.widget<Text>(glyph).style!.fontSize, WsMetrics.fsSmall);
    expect(circleColor(tester, glyph), tester.element(glyph).ws.accentSubtle);
  });

  testWidgets('an agent without an emoji shows its initial in white on the '
      'accent circle, semibold at 11 px', (tester) async {
    await show(
      tester,
      open: null,
      agents: [agentOf('news-bot', title: 'Avalon', thread: 'thread-2')],
    );
    final glyph = find.text('A');
    expectOne(glyph);
    final ws = tester.element(glyph).ws;
    final style = tester.widget<Text>(glyph).style!;
    expect(style.color, ws.onAccent);
    expect(style.fontWeight, WsMetrics.fwSemibold);
    expect(style.fontSize, WsMetrics.fsCaption);
    expect(circleColor(tester, glyph), ws.accent);
  });

  testWidgets('an agent without a name shows ? on the accent circle', (
    tester,
  ) async {
    await show(
      tester,
      open: null,
      agents: [agentOf('news-bot', named: false, thread: 'thread-2')],
    );
    final glyph = find.text('?');
    expectOne(glyph);
    expect(circleColor(tester, glyph), tester.element(glyph).ws.accent);
  });

  testWidgets('the @ menu shows an agent’s emoji on the accent-subtle circle', (
    tester,
  ) async {
    await show(
      tester,
      agents: [
        agentOf('news-bot', title: 'Avalon', icon: '🗞️', thread: 'thread-2'),
      ],
    );
    await typeInComposer(tester, '@Avalon');
    final glyph = find.descendant(
      of: find.byType(MentionMenu),
      matching: find.text('🗞️'),
    );
    expectOne(glyph);
    expect(circleColor(tester, glyph), tester.element(glyph).ws.accentSubtle);
  });

  testWidgets('a mention answer shows the agent’s emoji on the accent-subtle '
      'circle', (tester) async {
    await show(
      tester,
      agents: [
        agentOf(
          'news-bot',
          title: 'Morning Desk',
          icon: '🗞️',
          thread: 'thread-7',
        ),
      ],
      transcript: [
        chatItem(
          item(1, BridgeItemKind.userMessage, ended: true),
          1,
          'Fix the move dialog.',
        ),
      ],
      turns: [turnOf(1, startedMs: 1000)],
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
    final glyph = find.descendant(
      of: find.byType(MentionBlock),
      matching: find.text('🗞️'),
    );
    expectOne(glyph);
    expect(circleColor(tester, glyph), tester.element(glyph).ws.accentSubtle);
  });

  testWidgets(
    'a 20 px agent icon and the 22 px Workspace icon share one center '
    'axis',
    (tester) async {
      final workspace = WorkspaceState(FakeWorkspace());
      addTearDown(workspace.dispose);
      workspace.open.value = await workspace.start(show: true);
      await show(
        tester,
        open: null,
        workspace: workspace,
        agents: [agentOf('news-bot', title: 'Avalon', thread: 'thread-2')],
      );
      await tap(tester, find.bySemanticsLabel('Messages'));
      final workspaceGlyph = find.descendant(
        of: find.byType(WorkspaceIcon),
        matching: find.byType(Text),
      );
      final agentGlyph = find.descendant(
        of: find.byKey(const Key('agent-agent-news-bot')),
        matching: find.text('A'),
      );
      expectOne(find.byType(WorkspaceIcon));
      expectOne(agentGlyph);
      expect(iconRect(tester, workspaceGlyph).size, const Size.square(22));
      expect(iconRect(tester, agentGlyph).size, const Size.square(20));
      expect(
        iconRect(tester, agentGlyph).center.dx,
        iconRect(tester, workspaceGlyph).center.dx,
      );
    },
  );

  testWidgets("the card's Name row picks the agent's icon", (tester) async {
    await show(tester, agents: [agentOf('news-bot', thread: 'thread-1')]);

    await tap(tester, find.byKey(const Key('agent icon')));
    await tester.enterText(find.byKey(const Key('icon search')), 'mon');
    await tester.pumpAndSettle();
    await tap(tester, find.text('💰').last);
    expect(
      project.calls,
      contains(
        'agent update agent-news-bot rename=null icon=💰 model=null permissions=null',
      ),
    );
    expect(find.text('💰'), findsNWidgets(2), reason: 'the row and the card');
  });

  testWidgets("the card's choices end at the same edge as its other rows", (
    tester,
  ) async {
    await show(tester, agents: [agentOf('news-bot', thread: 'thread-1')]);
    double end(Finder finder) => tester.getTopRight(finder.last).dx;
    Finder arrow(String label) => find.descendant(
      of: find.ancestor(of: find.text(label), matching: find.byType(CardRow)),
      matching: find.byIcon(LucideIcons.chevronDown),
    );
    final edge = end(find.text('Rename'));
    expect(end(arrow('Model')), closeTo(edge, 1));
    expect(end(arrow('Permissions')), closeTo(edge, 1));
  });

  testWidgets('a change to the agent is read at once: the card shows its new '
      'name and instructions', (tester) async {
    await show(
      tester,
      agents: [agentOf('news-bot', named: false, thread: 'thread-1')],
    );
    expectOne(find.text('Not named yet'));

    project.agentList = [
      agentOf('news-bot', title: 'Avalon', thread: 'thread-1'),
    ];
    project.instructionsText = '# Avalon\n\nSummarize the news.\n';
    project.session.emit(event(BridgeEventKind.agentChanged, 0));
    await tester.pumpAndSettle();

    expectNone(find.text('Not named yet'));
    expect(find.text('Avalon'), findsWidgets);
    expectOne(find.text('Summarize the news.'));
  });

  testWidgets('an agent that names itself in the background updates the list '
      'while another thread is open', (tester) async {
    await show(
      tester,
      agents: [agentOf('news-bot', named: false, thread: 'thread-agent')],
    );
    expectOne(find.text('New agent'));

    project.agentList = [
      agentOf('news-bot', title: 'Avalon', thread: 'thread-agent'),
    ];
    project.session.emit(event(BridgeEventKind.agentChanged, 0));
    await tester.pumpAndSettle();

    expectNone(find.text('New agent'));
    expectOne(find.text('Avalon'));
  });

  testWidgets('a thread opened before its agent was adopted shows the agent '
      'once the agent is announced', (tester) async {
    final state = await show(
      tester,
      threads: [threadOf('thread-2', title: 'Ops')],
    );
    await state.openThread('thread-2', root: acmeRoot);
    await tester.pumpAndSettle();
    expectNone(find.text('Read the feeds.'));

    project.agentList = [agentOf('news-bot', thread: 'thread-2')];
    project.announceAgentChange();
    await tester.pumpAndSettle();
    expectOne(find.text('Read the feeds.'));
  });

  testWidgets('a rename retitles the open thread in its header at once', (
    tester,
  ) async {
    await show(tester, agents: [agentOf('news-bot', thread: 'thread-1')]);
    final header = find.byKey(const Key('session-header'));
    expectOne(find.descendant(of: header, matching: find.text('Session')));

    project.agentList = [
      agentOf('news-bot', title: 'Avalon', thread: 'thread-1'),
    ];
    project.session.sessionTitle = 'Avalon';
    project.session.emit(event(BridgeEventKind.agentChanged, 0));
    await tester.pumpAndSettle();

    expectOne(find.descendant(of: header, matching: find.text('Avalon')));
    expectNone(find.descendant(of: header, matching: find.text('Session')));
  });

  testWidgets('a title that reaches the thread after the agent change is '
      'shown when the thread changes', (tester) async {
    await show(tester, agents: [agentOf('news-bot', thread: 'thread-1')]);
    final header = find.byKey(const Key('session-header'));

    project.agentList = [
      agentOf('news-bot', title: 'Avalon', thread: 'thread-1'),
    ];
    project.session.emit(event(BridgeEventKind.agentChanged, 0));
    await tester.pumpAndSettle();
    expectOne(find.descendant(of: header, matching: find.text('Session')));

    project.session.sessionTitle = 'Avalon';
    project.session.emit(event(BridgeEventKind.threadChanged, 1));
    await tester.pumpAndSettle();
    expectOne(find.descendant(of: header, matching: find.text('Avalon')));
    expectNone(find.descendant(of: header, matching: find.text('Session')));
  });

  testWidgets('an earlier title read that finishes after a later one does not '
      'replace the later title', (tester) async {
    await show(tester, agents: [agentOf('news-bot', thread: 'thread-1')]);
    final header = find.byKey(const Key('session-header'));
    final slow = Completer<void>();
    project.session.gates['title'] = slow;

    project.agentList = [
      agentOf('news-bot', title: 'Avalon', thread: 'thread-1'),
    ];
    project.session.emit(event(BridgeEventKind.agentChanged, 0));
    await tester.pump();
    project.session.sessionTitle = 'Avalon';
    project.session.emit(event(BridgeEventKind.threadChanged, 1));
    await tester.pumpAndSettle();
    expectOne(find.descendant(of: header, matching: find.text('Avalon')));

    slow.complete();
    await tester.pumpAndSettle();
    expectOne(find.descendant(of: header, matching: find.text('Avalon')));
    expectNone(find.descendant(of: header, matching: find.text('Session')));
  });

  testWidgets("the card's Instructions row saves the text it changes", (
    tester,
  ) async {
    await show(tester, agents: [agentOf('news-bot', thread: 'thread-1')]);
    project.instructionsText = '# news-bot\n\nRead the feeds.\n';

    await tap(tester, find.text('Instructions'));
    expect(
      tester
          .widget<TextField>(find.byKey(const Key('agent-text')))
          .controller!
          .text,
      contains('Read the feeds.'),
    );
    await tester.enterText(
      find.byKey(const Key('agent-text')),
      '# news-bot\n\nSummarize the feeds.\n',
    );
    await tap(tester, find.text('Save'));

    expect(project.instructionsText, '# news-bot\n\nSummarize the feeds.\n');
  });

  testWidgets('instructions that cannot be read show a dialog to cancel', (
    tester,
  ) async {
    await show(tester, agents: [agentOf('news-bot', thread: 'thread-1')]);
    project.instructionsError = 'unreadable';

    await tap(tester, find.text('Instructions'));
    await tester.pumpAndSettle();
    expect(find.text('Cancel'), findsOneWidget);
    expect(find.byType(LoadingRow), findsNothing);
    expect(
      find.textContaining('Could not read the instructions'),
      findsOneWidget,
    );
  });

  testWidgets('a thread opened from its agent shows the agent’s permissions', (
    tester,
  ) async {
    final state = await show(
      tester,
      open: null,
      agents: [agentOf('news-bot', thread: 'thread-1')],
    );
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
    final state = await show(
      tester,
      agents: [agentOf('news-bot', thread: 'thread-1')],
    );

    await tester.tap(
      find.byKey(const Key('agent-agent-news-bot')),
      buttons: kSecondaryButton,
    );
    await tester.pumpAndSettle();
    await tap(tester, find.text('Remove agent…'));
    expectOne(find.text('Remove agent “news-bot”?'));
    expect(project.calls, isNot(contains('agent remove agent-news-bot')));

    await tap(tester, find.text('Remove agent'));
    expect(project.calls, contains('agent remove agent-news-bot'));
    expect(
      state.notice.value?.text,
      'Removed news-bot; its memory stays in /home/agents/news-bot/memory.',
    );
  });

  testWidgets('the agent row menu renames the agent and changes its icon', (
    tester,
  ) async {
    await show(
      tester,
      open: null,
      agents: [agentOf('news-bot', thread: 'thread-2')],
    );

    await tester.tap(find.text('news-bot'), buttons: kSecondaryButton);
    await tester.pumpAndSettle();
    await tap(tester, find.text('Rename…'));
    await tester.enterText(find.byKey(const Key('agent-text')), ' Avalon  ');
    await tap(tester, find.text('Rename').last);
    expect(
      project.calls,
      contains(
        'agent update agent-news-bot rename=Avalon model=null permissions=null',
      ),
    );
    expectOne(find.text('Avalon'));

    await tester.tap(find.text('Avalon'), buttons: kSecondaryButton);
    await tester.pumpAndSettle();
    await tap(tester, find.text('Change icon…'));
    await tester.enterText(find.byKey(const Key('icon search')), 'mon');
    await tester.pumpAndSettle();
    await tap(tester, find.text('💰').last);
    expect(
      project.calls,
      contains(
        'agent update agent-news-bot rename=null icon=💰 model=null permissions=null',
      ),
    );
  });

  Future<void> rowMenuBesideTheRow(WidgetTester tester) async {
    final row = find.byKey(const Key('agent-agent-news-bot'));
    final at = tester.getCenter(row);

    await tester.tap(row, buttons: kSecondaryButton);
    await tester.pumpAndSettle();
    expectOne(find.text('Rename…'));
    expect(tester.getSize(find.byType(Menu)).width, 256);
    expect(tester.getTopLeft(find.byType(Menu)), at);
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expectNone(find.text('Rename…'));

    await tester.tap(row, buttons: kSecondaryButton);
    await tester.pumpAndSettle();
    await tester.tapAt(const Offset(380, 760));
    await tester.pumpAndSettle();
    expectNone(find.text('Rename…'));
    expectOne(row);
  }

  testWidgets('a right-click on an agent row opens its menu beside the row, '
      'and Escape or a click elsewhere closes it', (tester) async {
    await show(
      tester,
      open: null,
      agents: [agentOf('news-bot', thread: 'thread-2')],
    );
    await rowMenuBesideTheRow(tester);
  });

  testWidgets('the New agent page is left by Escape, and by its back control '
      'to the thread that was open', (tester) async {
    await show(tester);
    await tap(tester, find.byKey(const Key('new-agent')));
    expectOne(find.text('What should this agent do?'));
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expectNone(find.text('What should this agent do?'));

    await tap(tester, find.byKey(const Key('new-agent')));
    await tap(tester, find.byKey(const Key('new agent back')));
    expectNone(find.text('What should this agent do?'));
    expect(project.calls.last, 'open thread-1');
  });

  testWidgets('the New agent page keeps its own draft: the open thread draft '
      'returns when it is left, and its text is never sent to that thread', (
    tester,
  ) async {
    await show(tester);
    await typeInComposer(tester, 'Summarize the feeds.');
    await tap(tester, find.byKey(const Key('new-agent')));
    expect(composerText(tester), isEmpty);
    await typeInComposer(tester, 'Triage new issues.');
    await tap(tester, find.byKey(const Key('new agent back')));
    expect(composerText(tester), 'Summarize the feeds.');

    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
    expect(project.session.calls.where((call) => call.startsWith('send')), [
      'send Summarize the feeds.',
    ]);
  });

  testWidgets('selecting New agent again keeps the open New agent page with '
      'its typed text and its Back destination', (tester) async {
    await show(tester);
    await tap(tester, find.byKey(const Key('new-agent')));
    await typeInComposer(tester, 'Triage new issues.');
    await tap(tester, find.byKey(const Key('new-agent')));
    expect(composerText(tester), 'Triage new issues.');

    await tap(tester, find.byKey(const Key('new agent back')));
    expect(project.calls.last, 'open thread-1');
  });

  testWidgets('a creation from an open thread keeps the draft of that thread '
      'for when it is opened again, and the new agent starts with an empty '
      'composer', (tester) async {
    await show(tester, threads: [threadOf('thread-1', title: 'Feeds')]);
    await typeInComposer(tester, 'Summarize the feeds.');
    await createAgent(tester);
    expect(project.calls, contains('open ${project.agentStartThreads.single}'));
    expect(composerText(tester), isEmpty);

    await tap(tester, find.text('Feeds'));
    expect(project.calls, contains('open thread-1'));
    expect(composerText(tester), 'Summarize the feeds.');
  });

  testWidgets(
    'a New agent request left unsent stays on the New agent page: the '
    'agent opened next starts empty, and the thread draft returns when that '
    'thread is opened again',
    (tester) async {
      await show(
        tester,
        threads: [threadOf('thread-1', title: 'Feeds')],
        agents: [agentOf('news-bot', thread: 'thread-2')],
      );
      await typeInComposer(tester, 'Summarize the feeds.');
      await tap(tester, find.byKey(const Key('new-agent')));
      await typeInComposer(tester, 'Triage new issues.');
      await tap(tester, find.text('news-bot'));
      expect(project.calls, contains('open thread-2'));
      expect(composerText(tester), isEmpty);

      await tap(tester, find.text('Feeds'));
      expect(project.calls, contains('open thread-1'));
      expect(composerText(tester), 'Summarize the feeds.');
    },
  );

  testWidgets('a thread opened from a New agent page shows no agent text, and '
      'no send reaches that thread with it while the thread is still opening', (
    tester,
  ) async {
    await show(
      tester,
      threads: [
        threadOf('thread-1', title: 'Feeds'),
        threadOf('thread-2', title: 'Ops'),
      ],
    );
    await tap(tester, find.byKey(const Key('new-agent')));
    await typeInComposer(tester, 'Triage new issues.');
    final subscribing = Completer<void>();
    project.session.gates['subscribe'] = subscribing;
    await tester.tap(find.text('Ops'));
    await tester.pump();
    expect(composerText(tester), isEmpty);

    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pump();
    expect(project.session.calls, isNot(contains('send Triage new issues.')));

    subscribing.complete();
    await tester.pumpAndSettle();
    await tap(tester, find.byKey(const Key('new-agent')));
    expect(composerText(tester), 'Triage new issues.');
  });

  testWidgets('each open thread keeps its own composer text when another '
      'thread is opened and then reopened', (tester) async {
    await show(
      tester,
      threads: [threadOf('thread-1', title: 'Feeds')],
      agents: [agentOf('news-bot', thread: 'thread-2')],
    );
    await typeInComposer(tester, 'Summarize the feeds.');
    await tap(tester, find.text('news-bot'));
    expect(composerText(tester), isEmpty);
    await typeInComposer(tester, 'Ask the bot.');

    await tap(tester, find.text('Feeds'));
    expect(composerText(tester), 'Summarize the feeds.');
    await tap(tester, find.text('news-bot'));
    expect(composerText(tester), 'Ask the bot.');
  });

  testWidgets('undo in one thread never brings back text typed in another', (
    tester,
  ) async {
    await show(
      tester,
      threads: [threadOf('thread-1', title: 'Feeds')],
      agents: [agentOf('news-bot', thread: 'thread-2')],
    );
    await typeInComposer(tester, 'Summarize the feeds.');
    await tester.pump(const Duration(seconds: 1));
    await typeInComposer(tester, '');
    await tester.pump(const Duration(seconds: 1));
    await tap(tester, find.text('news-bot'));
    await tester.tap(find.byKey(const Key('composer')));
    await tester.pumpAndSettle();

    await undo(tester);
    expect(composerText(tester), isEmpty);
  }, variant: TargetPlatformVariant.only(TargetPlatform.macOS));

  testWidgets('a send that fails after its thread was left goes back into that '
      'thread, not into the one open now', (tester) async {
    await show(
      tester,
      threads: [threadOf('thread-1', title: 'Feeds')],
      agents: [agentOf('news-bot', thread: 'thread-2')],
    );
    final sending = Completer<void>();
    project.session.gates['send'] = sending;
    project.session.failures['send'] = 'the host is busy';
    await typeInComposer(tester, 'Summarize the feeds.');
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
    await tap(tester, find.text('news-bot'));
    expect(composerText(tester), isEmpty);

    sending.complete();
    await tester.pumpAndSettle();
    expect(composerText(tester), isEmpty);

    await tap(tester, find.text('Feeds'));
    expect(composerText(tester), 'Summarize the feeds.');
  });

  testWidgets('a sent message leaves no draft behind in its thread', (
    tester,
  ) async {
    await show(
      tester,
      threads: [threadOf('thread-1', title: 'Feeds')],
      agents: [agentOf('news-bot', thread: 'thread-2')],
    );
    await typeInComposer(tester, 'Summarize the feeds.');
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
    expect(project.session.calls, contains('send Summarize the feeds.'));

    await tap(tester, find.text('news-bot'));
    await tap(tester, find.text('Feeds'));
    expect(composerText(tester), isEmpty);
  });

  testWidgets(
    'the same thread id on two hosts keeps each host\'s draft apart',
    (tester) async {
      final state = await show(
        tester,
        threads: [threadOf('thread-1', title: 'Feeds')],
      );
      await typeInComposer(tester, 'Local draft.');
      await state.addHost('remote', FakeAgentHost()..environment = 'env-b');
      await state.openThread('thread-1', address: 'remote', root: acmeRoot);
      await tester.pumpAndSettle();
      expect(composerText(tester), isEmpty);

      await state.openThread('thread-1', root: acmeRoot);
      await tester.pumpAndSettle();
      expect(composerText(tester), 'Local draft.');
    },
  );

  testWidgets(
    'a thread whose host cannot name its environment stays closed and '
    'says why',
    (tester) async {
      final state = await show(
        tester,
        threads: [threadOf('thread-1', title: 'Feeds')],
        open: null,
      );
      final remote = FakeAgentHost()
        ..failures['environmentId'] = 'the host is offline';
      await expectLater(state.addHost('remote', remote), throwsA(anything));
      await state.openThread('thread-1', address: 'remote', root: acmeRoot);
      await tester.pumpAndSettle();
      expect(state.open.value.thread, isNot('thread-1'));
      expect(state.notice.value?.text, contains('Could not open the thread:'));
    },
  );

  testWidgets('a thread replaced while its host is still opening it never '
      'opens', (tester) async {
    final state = await show(
      tester,
      threads: [
        threadOf('thread-1', title: 'Feeds'),
        threadOf('thread-2', title: 'Ops'),
      ],
      open: null,
    );
    await state.addHost('remote', FakeAgentHost()..environment = 'env-b');
    final opening = Completer<void>();
    project.hold = opening;
    unawaited(state.openThread('thread-1', root: acmeRoot));
    await tester.pumpAndSettle();
    expect(project.calls, contains('open thread-1'));
    await state.openThread('thread-2', address: 'remote', root: acmeRoot);
    await tester.pumpAndSettle();
    opening.complete();
    await tester.pumpAndSettle();
    expect(state.open.value.thread, 'thread-2');
  });

  testWidgets('a thread clicked while another still opens shows at once, and '
      'the earlier open never lands on it', (tester) async {
    final state = await show(
      tester,
      threads: [
        threadOf('thread-1', title: 'Feeds'),
        threadOf('thread-2', title: 'Ops'),
      ],
      open: null,
    );
    project.sessions['thread-1'] = FakeSession(id: 'thread-1')
      ..sessionTitle = 'Feeds late'
      ..chosen = choiceOf('late-model')
      ..current = snapshotOf(transcript: [reply(1, 'Late feeds reply.')]);
    project.sessions['thread-2'] = FakeSession(id: 'thread-2')
      ..sessionTitle = 'Ops'
      ..chosen = choiceOf('gpt-6.1')
      ..current = snapshotOf(transcript: [reply(1, 'Ops reply.')]);
    final earlier = Completer<void>();
    project.hold = earlier;
    unawaited(state.openThread('thread-1', root: acmeRoot));
    await tester.pumpAndSettle();
    project.hold = null;
    final clicked = state.openThread('thread-2', root: acmeRoot);
    expect(state.open.value.thread, 'thread-2');
    await clicked;
    earlier.complete();
    await tester.pumpAndSettle();
    expect(state.thread.session?.id, 'thread-2');
    expect(state.thread.sessionTitle.value, 'Ops');
    expect(state.thread.model.value?.model, 'gpt-6.1');
    final texts = [
      for (final item in state.thread.items.value) item.text.value,
    ];
    expect(texts, contains('Ops reply.'));
    expect(texts, isNot(contains('Late feeds reply.')));
  });

  testWidgets('a thread that fails to open stays selected and empty, with the '
      'error in the status bar', (tester) async {
    final state = await show(
      tester,
      threads: [
        threadOf('thread-1', title: 'Feeds'),
        threadOf('thread-2', title: 'Ops'),
      ],
    );
    project.openError = 'the host is busy';
    await state.openThread('thread-2', root: acmeRoot);
    await tester.pumpAndSettle();
    expect(state.open.value.thread, 'thread-2');
    expect(state.thread.session, isNull);
    expect(state.thread.items.value, isEmpty);
    expect(state.notice.value?.text, contains('Could not open the thread'));
  });

  testWidgets('Submit stays off until the opened thread has loaded', (
    tester,
  ) async {
    final state = await show(
      tester,
      threads: [threadOf('thread-1', title: 'Feeds')],
      open: null,
    );
    final loading = Completer<void>();
    project.hold = loading;
    unawaited(state.openThread('thread-1', root: acmeRoot));
    await tester.pumpAndSettle();
    await typeInComposer(tester, 'Follow up');
    SendButton submit() => tester.widget<SendButton>(find.byType(SendButton));
    expect(submit().onPressed, isNull);
    loading.complete();
    await tester.pumpAndSettle();
    expect(submit().onPressed, isNotNull);
  });

  testWidgets('an agent’s own thread keeps its composer while it attaches', (
    tester,
  ) async {
    final state = await show(
      tester,
      agents: [agentOf('news-bot', thread: 'thread-1')],
      open: null,
    );
    final attaching = Completer<void>();
    project.session.gates['subscribe'] = attaching;
    unawaited(state.openThread('thread-1', root: acmeRoot));
    await tester.pump();
    expectNone(find.textContaining('An earlier thread of news-bot'));
    expectOne(find.byType(SendButton));
    attaching.complete();
    await tester.pumpAndSettle();
  });

  testWidgets('a send that starts a new thread and fails returns its text to '
      'the thread it was sent from', (tester) async {
    final state = await show(tester);
    await typeInComposer(tester, 'Start fresh.');
    project.openError = 'the host is busy';
    await pressMetaOption(tester, LogicalKeyboardKey.enter);
    expect(composerText(tester), isEmpty);

    project.openError = null;
    await state.openThread('thread-1', root: acmeRoot);
    await tester.pumpAndSettle();
    expect(composerText(tester), 'Start fresh.');
  });

  testWidgets('a file added to chat from the Files tab lands in the composer', (
    tester,
  ) async {
    await show(tester);
    project.session.files['README.md'] = '# Feeds\n';
    await typeInComposer(tester, 'Check');
    await pressMetaOption(tester, LogicalKeyboardKey.keyB);
    await tap(tester, find.byKey(const Key('right panel tab Files')));
    await tester.tap(find.text('README.md'), buttons: kSecondaryButton);
    await tester.pumpAndSettle();
    await tap(tester, find.text('Add to chat'));
    expect(composerText(tester), 'Check @README.md ');
  });

  testWidgets('an unsent draft survives a Workspace switch, which remounts the '
      'shell', (tester) async {
    final state = await show(tester);
    await typeInComposer(tester, 'Unsent draft.');
    await pumpApp(
      tester,
      AgentShell(key: UniqueKey(), state: state, parseDiff: parsePatch),
    );
    expect(composerText(tester), 'Unsent draft.');
  });

  testWidgets('a send that fails after a question card replaced the composer '
      'returns its text when the composer is back', (tester) async {
    final state = await show(tester);
    final sending = Completer<void>();
    project.session.gates['send'] = sending;
    project.session.failures['send'] = 'the host is busy';
    await typeInComposer(tester, 'Summarize the feeds.');
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
    state.thread.request.value = questionsOf('q1', [
      questionOf('q1', 'Which feed?'),
    ]);
    await tester.pumpAndSettle();

    sending.complete();
    await tester.pumpAndSettle();
    state.thread.request.value = null;
    await tester.pumpAndSettle();
    expect(composerText(tester), 'Summarize the feeds.');
  });

  testWidgets('the agent row menu opens beside its row while the New agent '
      'page is open', (tester) async {
    await show(
      tester,
      open: null,
      agents: [agentOf('news-bot', thread: 'thread-2')],
    );
    await tap(tester, find.byKey(const Key('new-agent')));
    await rowMenuBesideTheRow(tester);
  });

  testWidgets('agents are listed above the threads, and their threads only '
      'there', (tester) async {
    await show(
      tester,
      open: null,
      agents: [
        agentOf(
          'news-bot',
          thread: 'thread-2',
          threads: ['thread-2', 'thread-0'],
          nextRunMs: DateTime(
            DateTime.now().year,
            DateTime.now().month,
            DateTime.now().day,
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

    final agents = tester.getTopLeft(find.text('Agents'));
    final threads = tester.getTopLeft(find.text('Threads'));
    expect(agents.dy, lessThan(threads.dy));
    expectOne(find.text('news-bot'));
    expectOne(find.textContaining('next '));
    expectNone(find.text('news-bot earlier'));
    expectOne(find.text('Fix the move dialog'));

    await tap(tester, find.text('news-bot'));
    expect(project.calls, contains('open thread-2'));

    await show(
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
    expectNone(find.byKey(const Key('composer')));
    await tap(tester, find.text('Open current thread'));
    expect(project.calls, contains('open thread-2'));
  });

  testWidgets('a thread opened while its new agent is being created stays '
      'open when the agent is created', (tester) async {
    await show(
      tester,
      threads: [threadOf('thread-1', title: 'Feeds')],
      open: null,
    );
    final creating = await createAgent(tester, gated: true);
    await tap(tester, find.text('Feeds'));

    creating.complete();
    await tester.pumpAndSettle();

    expect(project.calls, contains('open thread-1'));
    expect(
      project.calls,
      isNot(contains('open ${project.agentStartThreads.single}')),
    );
  });

  testWidgets('finishing an earlier creation after the person opened New agent '
      'again keeps that New agent page open', (tester) async {
    await show(tester, open: null);
    final creating = await createAgent(tester, gated: true);
    await tap(tester, find.byKey(const Key('new-agent')));
    expectOne(find.text('What should this agent do?'));

    creating.complete();
    await tester.pumpAndSettle();

    expectOne(find.text('What should this agent do?'));
  });

  testWidgets('a creation that fails after the person opened another thread '
      'keeps its request for the New agent page, not the thread composer', (
    tester,
  ) async {
    await show(
      tester,
      threads: [threadOf('thread-1', title: 'Feeds')],
      open: null,
    );
    final creating = await createAgent(
      tester,
      gated: true,
      failure: 'the host is busy',
    );
    await tap(tester, find.text('Feeds'));

    creating.complete();
    await tester.pumpAndSettle();

    expect(composerText(tester), isEmpty);
    expectOne(find.textContaining('Could not start the agent'));
    await tap(tester, find.byKey(const Key('new-agent')));
    expect(composerText(tester), 'Triage new issues.');
  });

  testWidgets('a creation that fails returns its request to the New agent '
      'page', (tester) async {
    await show(tester, open: null);
    await createAgent(tester, failure: 'the host is busy');

    expect(composerText(tester), isEmpty);
    await tap(tester, find.byKey(const Key('new-agent')));
    expect(composerText(tester), 'Triage new issues.');
  });

  testWidgets(
    'a new agent is shown on the click: selected, loading in place of '
    'messages, with Submit off until it is created',
    (tester) async {
      final state = await show(tester, open: null);
      await tap(tester, find.byKey(const Key('new-agent')));
      final creating = Completer<void>();
      project.gates['agentStart'] = creating;
      await typeInComposer(tester, 'Triage new issues.');
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      await tester.pump();
      SendButton submit() => tester.widget<SendButton>(find.byType(SendButton));

      await tester.pump(const Duration(seconds: 1));
      expect(state.open.value.thread, project.agentStartThreads.single);
      expectOne(
        find.descendant(
          of: find.byKey(const Key('session-header')),
          matching: find.text('New agent'),
        ),
      );
      expect(find.text('New agent'), findsWidgets);
      expectOne(find.text('Loading…'));
      expectNone(find.textContaining('What should we build'));
      expectNone(find.text('What should this agent do?'));
      expectOne(find.byKey(const Key('composer')));
      expect(submit().onPressed, isNull);

      creating.complete();
      await tester.pumpAndSettle();
    },
  );

  testWidgets('a creation that fails stays selected and empty, with the error '
      'in the status bar', (tester) async {
    final state = await show(tester, open: null);
    await createAgent(tester, failure: 'the host is busy');

    expect(state.open.value.thread, project.agentStartThreads.single);
    expect(state.agents.composing.value, isFalse);
    expect(state.thread.items.value, isEmpty);
    expectNone(find.text('What should this agent do?'));
    expect(state.notice.value?.text, contains('Could not start the agent'));
    expect(composerText(tester), isEmpty);
  });

  testWidgets('a retry after a creation the host recorded opens that agent '
      'instead of creating it again', (tester) async {
    final state = await show(tester, open: null);
    await createAgent(tester, failure: 'the connection dropped');
    final id = project.agentStartThreads.single;
    project.agentList = [agentOf('news-bot', thread: id)];

    await tap(tester, find.byKey(const Key('new-agent')));
    await tap(tester, find.byKey(const Key('composer')));
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();

    expect(project.agentStartThreads, [id]);
    expect(project.calls, contains('open $id'));
    expect(state.open.value.thread, id);
    expect(state.notice.value?.text, contains('already created'));
  });

  testWidgets('a retry after a creation the host did not record creates the '
      'agent again under the same thread id', (tester) async {
    final state = await show(tester, open: null);
    await createAgent(tester, failure: 'the host is busy');
    final id = project.agentStartThreads.single;

    await tap(tester, find.byKey(const Key('new-agent')));
    await tap(tester, find.byKey(const Key('composer')));
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();

    expect(project.agentStartThreads, [id, id]);
    expect(state.open.value.thread, id);
    expectNone(find.text('What should this agent do?'));
  });

  testWidgets('New thread after a creation that failed opens a new thread, '
      'not the failed agent draft', (tester) async {
    final state = await show(tester, open: null);
    await createAgent(tester, failure: 'the host is busy');
    final failed = state.thread;

    state.newSession();
    await tester.pumpAndSettle();

    expect(identical(state.thread, failed), isFalse);
  });

  testWidgets('a new agent opens under the thread id made at the click, '
      'before its creation finishes', (tester) async {
    await show(tester, open: null);
    final creating = await createAgent(tester, gated: true);

    final id = project.agentStartThreads.single;
    expect(id, matches(RegExp(r'^thread-[0-9a-f]{24}$')));
    expectNone(find.text('What should this agent do?'));
    expect(project.calls, isNot(contains('open $id')));

    creating.complete();
    await tester.pumpAndSettle();

    expect(project.calls, contains('open $id'));
    expectNone(find.text('What should this agent do?'));
  });

  testWidgets('a new agent starts as a Chat whose first message is its '
      'job', (tester) async {
    await show(tester, open: null);

    await tap(tester, find.byKey(const Key('new-agent')));
    expectOne(find.text('What should this agent do?'));
    expectOne(find.text('New agent'));

    await tap(tester, find.text('Triage new issues.'));
    expect(
      tester
          .widget<TextField>(find.byKey(const Key('composer')))
          .controller!
          .text,
      'Triage new issues.',
    );
    await typeInComposer(tester, 'Triage new issues.');
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();

    expect(project.calls, contains('agent start Triage new issues.'));
    expect(project.calls, contains('open ${project.agentStartThreads.single}'));
    expectNone(find.text('What should this agent do?'));
  });

  testWidgets(
    "an agent's changes show after its turn with undo and run now, and a routine's change waits until applied",
    (tester) async {
      final routine = routineOf('task-1', 'Morning news');
      await show(
        tester,
        agents: [agentOf('news-bot', thread: 'thread-1')],
        automations: [routine],
        transcript: [
          chatItem(
            item(1, BridgeItemKind.userMessage, ended: true),
            1,
            'Every weekday at 7:30, read our feeds.',
          ),
          chatItem(
            item(2, BridgeItemKind.assistantMessage, ended: true),
            1,
            'Done.',
          ),
        ],
        turns: [turnOf(1, checkpoint: false)],
        changes: [
          changeOf(1, BridgeAgentChangeKind.name, after: 'news-bot'),
          changeOf(
            2,
            BridgeAgentChangeKind.instructions,
            before: '',
            after: '# news-bot\n\nRead the feeds.\n',
          ),
          changeOf(3, BridgeAgentChangeKind.routineAdded, routine: routine),
          changeOf(
            4,
            BridgeAgentChangeKind.instructions,
            turn: 1,
            undone: true,
          ),
        ],
      );

      expectOne(find.text('Named itself news-bot'));
      expectOne(find.text('Instructions saved · 3 lines'));
      expectOne(find.text('Routine added: Morning news · Every 60 min'));
      expectOne(find.text('Undone'));
      expectNone(find.byKey(const Key('change-1-Undo')));

      await tap(tester, find.byKey(const Key('change-3-Run now')));
      expect(project.session.calls, contains('run automation task-1'));

      await tap(tester, find.byKey(const Key('change-3-Undo')));
      expect(project.calls, contains('agent undo agent-news-bot 3'));

      await show(
        tester,
        agents: [agentOf('news-bot', thread: 'thread-1')],
        transcript: [
          chatItem(
            item(1, BridgeItemKind.userMessage, ended: true, routine: 'task-1'),
            1,
            'Check the feeds.',
          ),
          chatItem(
            item(2, BridgeItemKind.assistantMessage, ended: true),
            1,
            'I would read them twice.',
          ),
        ],
        turns: [turnOf(1, checkpoint: false)],
        automations: [routine],
        changes: [
          changeOf(
            5,
            BridgeAgentChangeKind.instructions,
            before: '# news-bot\n',
            after: '# news-bot\n\nRead twice.\n',
            held: true,
          ),
          changeOf(
            6,
            BridgeAgentChangeKind.routineAdded,
            routine: routine,
            held: true,
            undone: true,
          ),
        ],
      );

      expectOne(find.text('Waiting for you · Instructions saved · 3 lines'));
      expectOne(find.text('Discarded'));
      expectNone(find.byKey(const Key('change-6-Run now')));

      await tap(tester, find.byKey(const Key('change-5-Apply')));
      expect(project.calls, contains('agent apply agent-news-bot 5'));
      await tap(tester, find.byKey(const Key('change-5-Discard')));
      expect(project.calls, contains('agent undo agent-news-bot 5'));
    },
  );

  testWidgets('the card shows the agent, renames it and adds a webhook '
      'routine', (tester) async {
    await show(tester, agents: [agentOf('news-bot', thread: 'thread-1')]);

    expectOne(find.text('Agent'));
    expectOne(find.text('Read the feeds.'));
    expect(
      find.text('Supervised'),
      findsNWidgets(2),
      reason: 'the card row and the composer show the agent’s permissions',
    );

    await tap(tester, find.text('Rename'));
    await tester.enterText(find.byKey(const Key('agent-text')), 'morning-news');
    await tap(tester, find.text('Rename').last);
    expect(
      project.calls,
      contains(
        'agent update agent-news-bot rename=morning-news model=null '
        'permissions=null',
      ),
    );
    expect(project.agentList.single.title, 'morning-news');

    await tap(tester, find.byKey(const Key('add-routine')));
    await tap(tester, find.text('Webhook'));
    await tester.enterText(
      find.byKey(const Key('routine-prompt')),
      'A feed sent: {{body}}',
    );
    await tap(tester, find.byKey(const Key('routine-add')));
    expect(
      project.calls,
      contains('agent routine agent-news-bot A feed sent: {{body}} webhook'),
    );
    expectOne(find.text('http://127.0.0.1:3773/api/hooks/task-9/secret'));
  });

  testWidgets('a mention names the agent by its slug in the message and shows '
      'its display title', (tester) async {
    await show(
      tester,
      agents: [agentOf('news-bot', title: 'Morning Desk', thread: 'thread-7')],
      transcript: [
        chatItem(
          item(1, BridgeItemKind.userMessage, ended: true),
          1,
          'Fix the move dialog.',
        ),
      ],
      turns: [turnOf(1, startedMs: 1000)],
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

    expectOne(find.text('@news-bot is main green?'));
    expectNone(find.text('@Morning Desk is main green?'));
    expect(
      find.descendant(
        of: find.byType(MentionBlock),
        matching: find.text('Morning Desk'),
      ),
      findsOneWidget,
    );
  });

  testWidgets('an answered mention shows the agent’s title after a rename', (
    tester,
  ) async {
    await show(
      tester,
      agents: [agentOf('news-bot', title: 'Morning Desk', thread: 'thread-7')],
      transcript: [
        chatItem(
          item(1, BridgeItemKind.userMessage, ended: true),
          1,
          'Fix the move dialog.',
        ),
      ],
      turns: [turnOf(1, startedMs: 1000)],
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

    project.agentList = [
      agentOf('news-bot', title: 'Avalon', thread: 'thread-7'),
    ];
    project.announceAgentChange();
    await tester.pumpAndSettle();

    final card = find.byType(MentionBlock);
    expectOne(find.descendant(of: card, matching: find.text('Avalon')));
    expectNone(find.descendant(of: card, matching: find.text('Morning Desk')));
  });

  testWidgets('a mention keeps the icon of an agent that is no longer listed', (
    tester,
  ) async {
    await show(
      tester,
      agents: const [],
      transcript: [
        chatItem(
          item(1, BridgeItemKind.userMessage, ended: true),
          1,
          'Fix the move dialog.',
        ),
      ],
      turns: [turnOf(1, startedMs: 1000)],
      mentions: [
        BridgeMention(
          agent: 'agent-news-bot',
          name: 'news-bot',
          title: 'Morning Desk',
          icon: '🦊',
          thread: 'thread-7',
          message: 'msg-1',
          text: 'is main green?',
          createdMs: 2000,
          answered: true,
          answer: 'Yes, CI passed at 10:12.',
        ),
      ],
    );
    expectOne(
      find.descendant(of: find.byType(MentionBlock), matching: find.text('🦊')),
    );
  });

  testWidgets('a message starting with an agent goes to that agent and shows '
      'its answer', (tester) async {
    await show(
      tester,
      agents: [agentOf('release-watch', thread: 'thread-7')],
      transcript: [
        chatItem(
          item(1, BridgeItemKind.userMessage, ended: true),
          1,
          'Fix the move dialog.',
        ),
      ],
      turns: [turnOf(1, startedMs: 1000)],
      mentions: [
        BridgeMention(
          agent: 'agent-release-watch',
          name: 'release-watch',
          title: 'release-watch',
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

    expectOne(find.text('@release-watch is main green?'));
    expectOne(find.text('Yes, CI passed at 10:12.'));

    await typeInComposer(tester, '@rel');
    expect(find.text('Agents'), findsWidgets);
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
    await typeInComposer(tester, '@release-watch did the nightly pass?');
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();

    expect(
      project.calls,
      contains(
        'agent mention agent-release-watch thread-1 did the nightly pass?',
      ),
    );
    expect(
      project.session.calls.where((call) => call.startsWith('send')),
      isEmpty,
    );
  });

  testWidgets('agents that share a display name are told apart by their slugs, '
      'and either one finds them', (tester) async {
    await show(
      tester,
      agents: [
        agentOf('news-bot', title: 'Avalon', thread: 'thread-2'),
        agentOf('morning-desk', title: 'Avalon', thread: 'thread-3'),
      ],
    );

    Finder inMenu(String text) => find.descendant(
      of: find.byType(MentionMenu),
      matching: find.text(text),
    );

    await typeInComposer(tester, '@Avalon');
    expect(inMenu('Avalon'), findsNWidgets(2));
    expectOne(inMenu('news-bot'));
    expectOne(inMenu('morning-desk'));

    await typeInComposer(tester, '@morning');
    expectOne(inMenu('Avalon'));
    expectOne(inMenu('morning-desk'));
    expectNone(inMenu('news-bot'));
  });

  testWidgets('an agent without an icon shows the whole first character of its '
      'name', (tester) async {
    await show(
      tester,
      open: null,
      agents: [agentOf('news-bot', title: '👍🏽 Ops', thread: 'thread-2')],
    );
    expectOne(find.text('👍🏽'));
  });

  testWidgets('the mention picker shows the whole first character of an agent '
      'name', (tester) async {
    await show(
      tester,
      agents: [agentOf('news-bot', title: '👍🏽 Ops', thread: 'thread-2')],
    );
    await typeInComposer(tester, '@Ops');
    expectOne(
      find.descendant(
        of: find.byType(MentionMenu),
        matching: find.text('👍🏽'),
      ),
    );
  });

  testWidgets(
    'switching threads closes an open mention picker and its choices',
    (tester) async {
      final state = await show(
        tester,
        agents: [agentOf('news-bot', title: 'Avalon', thread: 'thread-2')],
      );
      await typeInComposer(tester, '@Avalon');
      expectOne(find.byType(MentionMenu));

      await state.openThread('thread-3', root: acmeRoot);
      await tester.pumpAndSettle();
      expectNone(find.byType(MentionMenu));
      expect(composerText(tester), isEmpty);
    },
  );

  testWidgets('a file search that answers after another thread searched does '
      'not replace its files', (tester) async {
    final state = await show(tester);
    Finder inMenu(String text) => find.descendant(
      of: find.byType(MentionMenu),
      matching: find.text(text),
    );
    final git = project.session.gitBackend;
    final release = Completer<void>();
    git
      ..pathList = [
        BridgePathEntry(path: 'old.md', directory: false, ignored: false),
      ]
      ..gates['searchEntries'] = release;
    await typeInComposer(tester, '@md');
    await state.openThread('thread-3', root: acmeRoot);
    await tester.pumpAndSettle();
    git.pathList = [
      BridgePathEntry(path: 'new.md', directory: false, ignored: false),
    ];
    await typeInComposer(tester, '@md');
    expectOne(inMenu('new.md'));

    release.complete();
    await tester.pumpAndSettle();
    expectOne(inMenu('new.md'));
    expectNone(inMenu('old.md'));
  });
}
