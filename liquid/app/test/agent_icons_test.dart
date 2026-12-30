import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/agent_chat.dart';
import 'package:liquid/src/rust/api/agents.dart';

import 'chat_kit.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';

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
    expectOne(answered('🗞️'));

    await show(tester, agents: const [], mentions: [mention('🦊')]);
    expectOne(answered('🦊'));
  });
}
