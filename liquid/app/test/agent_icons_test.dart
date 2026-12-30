import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/agent_chat.dart';
import 'package:liquid/src/agent/mention_menu.dart';
import 'package:liquid/src/agent/session_card_rows.dart';
import 'package:liquid/src/agent/shell.dart';
import 'package:liquid/src/rust/api/agents.dart';
import 'package:liquid/src/theme/icons.dart';
import 'package:liquid/src/theme/theme.dart';
import 'package:liquid/src/theme/tokens.g.dart';
import 'package:liquid/src/workspace/workspace_state.dart';
import 'package:liquid/src/workspace/workspace_switcher.dart';

import 'chat_kit.dart';
import 'fake_backend.dart';
import 'core_workspace.dart';
import 'focus_kit.dart';

Finder _circle(Finder glyph) =>
    find.ancestor(of: glyph, matching: find.byType(Container)).first;

Rect _rect(WidgetTester tester, Finder glyph) => tester.getRect(_circle(glyph));

Color? _color(WidgetTester tester, Finder glyph) =>
    (tester.widget<Container>(_circle(glyph)).decoration! as BoxDecoration)
        .color;

void _onSubtle(WidgetTester tester, Finder glyph) {
  expectOne(glyph);
  expect(_color(tester, glyph), tester.element(glyph).ws.accentSubtle);
}

void main() {
  setUp(readPlainMarkdown);

  Future<ChatBench> show(
    WidgetTester tester, {
    required List<BridgeAgent> agents,
    List<BridgeMention> mentions = const [],
    String? open = 'thread-1',
  }) => showChat(
    tester,
    open: open,
    transcript: [
      if (mentions.isNotEmpty)
        chatItem(item(1, .userMessage, ended: true), 1, 'Fix the move dialog.'),
    ],
    turns: [if (mentions.isNotEmpty) turnOf(1, startedMs: 1000)],
    prepare: (host) => host
      ..agentList = agents
      ..mentionList = mentions,
  );

  BridgeMention mention(String icon) => BridgeMention(
    agent: 'agent-news-bot',
    name: 'news-bot',
    title: 'Morning Desk',
    icon: icon,
    thread: 'thread-7',
    message: 'msg-1',
    text: 'is main green?',
    createdMs: 2000,
    answered: true,
    answer: 'Yes, CI passed at 10:12.',
  );

  Finder answered(String icon) =>
      find.descendant(of: find.byType(MentionBlock), matching: find.text(icon));

  testWidgets('an agent with an emoji shows it on the accent-subtle circle in '
      'the agent list and in the @ menu', (tester) async {
    final chat = await show(
      tester,
      agents: [
        agentOf('news-bot', title: 'Avalon', icon: '🗞️', thread: 'thread-2'),
      ],
    );
    final glyph = find.text('🗞️');
    _onSubtle(tester, glyph);
    expect(tester.widget<Text>(glyph).style!.fontSize, WsMetrics.fsSmall);

    await chat.type('@Avalon');
    _onSubtle(
      tester,
      find.descendant(of: find.byType(MentionMenu), matching: glyph),
    );
  });

  testWidgets('an agent without an emoji shows its initial, or ? without a '
      'name, in white on the accent circle', (tester) async {
    await show(
      tester,
      open: null,
      agents: [
        agentOf('news-bot', title: 'Avalon', thread: 'thread-2'),
        agentOf('ops', named: false, thread: 'thread-3'),
      ],
    );
    for (final glyph in [find.text('A'), find.text('?')]) {
      expectOne(glyph);
      final ws = tester.element(glyph).ws;
      final style = tester.widget<Text>(glyph).style!;
      expect(style.color, ws.onAccent);
      expect(style.fontWeight, WsMetrics.fwSemibold);
      expect(style.fontSize, WsMetrics.fsCaption);
      expect(_color(tester, glyph), ws.accent);
    }
  });

  testWidgets('the details card shows ? for an agent without a name', (
    tester,
  ) async {
    await show(
      tester,
      agents: [agentOf('ops', named: false, thread: 'thread-1')],
    );
    expectOne(find.text('Not named yet'));
    expectOne(
      find.descendant(
        of: find.byKey(const Key('agent icon')),
        matching: find.text('?'),
      ),
    );
  });

  testWidgets('a mention answer shows the agent’s icon now, or the one it kept '
      'when the agent is no longer listed', (tester) async {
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
      mentions: [mention('')],
    );
    _onSubtle(tester, answered('🗞️'));

    await show(tester, agents: const [], mentions: [mention('🦊')]);
    expectOne(answered('🦊'));
  });

  testWidgets('a 20 px agent icon and the 22 px Workspace icon share one '
      'center axis', (tester) async {
    final chat = await show(
      tester,
      open: null,
      agents: [agentOf('news-bot', title: 'Avalon', thread: 'thread-2')],
    );
    final workspace = WorkspaceState(CoreWorkspace().bridge);
    addTearDown(workspace.dispose);
    workspace.open.value = await workspace.start(show: true);
    await pumpApp(tester, AgentShell(state: chat.state, workspace: workspace));
    await tap(tester, find.bySemanticsLabel('Messages'));
    final space = _rect(
      tester,
      find.descendant(
        of: find.byType(WorkspaceIcon),
        matching: find.byType(Text),
      ),
    );
    final agent = _rect(
      tester,
      find.descendant(
        of: find.byKey(const Key('agent-agent-news-bot')),
        matching: find.text('A'),
      ),
    );
    expect(space.size, const Size.square(22));
    expect(agent.size, const Size.square(20));
    expect(agent.center.dx, space.center.dx);
  });

  testWidgets('the card’s choices end at the same edge as its other rows', (
    tester,
  ) async {
    final chat = await show(
      tester,
      agents: [agentOf('news-bot', thread: 'thread-1')],
    );
    final workspace = WorkspaceState(CoreWorkspace().bridge);
    addTearDown(workspace.dispose);
    workspace.open.value = await workspace.start(show: true);
    await pumpApp(tester, AgentShell(state: chat.state, workspace: workspace));
    await tap(tester, find.bySemanticsLabel('Messages'));
    await tap(tester, find.byKey(const Key('agent-agent-news-bot')));
    double end(Finder finder) => tester.getTopRight(finder.last).dx;
    Finder arrow(String label) => find.descendant(
      of: find.ancestor(of: find.text(label), matching: find.byType(CardRow)),
      matching: find.byIcon(LucideIcons.chevronDown),
    );
    final edge = end(find.text('Rename'));
    expect(end(arrow('Model')), closeTo(edge, 1));
    expect(end(arrow('Workspace Role')), closeTo(edge, 1));
    expectNone(find.text('Permissions'));
  });
}
