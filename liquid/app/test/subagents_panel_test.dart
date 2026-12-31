import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/chat_settings.dart';
import 'package:liquid/src/agent/side_chat.dart';
import 'package:liquid/src/rust/third_party/meta_harness_core.dart';
import 'package:liquid/src/session/session_state.dart';

import 'chat_kit.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';

final _pane = find.byType(SideChatPane);

SubagentRow agentOf(
  String key, {
  int depth = 0,
  String? thread,
  SubagentState state = .done,
  SubagentAsk? ask,
  bool workflow = false,
  String? phase,
  String? detail,
  String? stop,
  (String, String, String)? elsewhere,
}) => SubagentRow(
  key: key,
  depth: depth,
  thread: thread,
  title: key,
  state: state,
  ask: ask,
  children: 0,
  workflow: workflow,
  phase: phase,
  cached: false,
  detail: detail,
  stop: stop,
  place: elsewhere?.$1,
  placeEnvironment: elsewhere?.$2,
  placeThread: elsewhere?.$3,
);

void main() {
  setUp(readPlainMarkdown);

  Future<ChatBench> show(
    WidgetTester tester,
    List<SubagentRow> agents, {
    ChatSettingsController? chat,
    bool provider = false,
  }) => showChat(
    tester,
    chat: chat,
    threads: [
      threadOf('thread-1', title: 'Fix login'),
      threadOf(
        'scout',
        title: 'Scout',
        signals: signalsOf(child: true, providerSubagent: provider),
      ),
    ],
    prepare: (host) {
      host.session.family = lineageOf(subagents: agents);
      host.sessions['scout'] = FakeSession(id: 'scout');
    },
  );

  testWidgets('the Subagents surface follows what each subagent does, and '
      'stops and opens it', (tester) async {
    const running = SubagentState.running;
    final chat = await show(tester, [
      agentOf(
        'Scout',
        thread: 'scout',
        state: running,
        detail: 'Reading the guide',
        stop: 's',
      ),
      agentOf('Deep', depth: 1, state: running, ask: .approval),
      agentOf('Check', state: .failed, detail: 'No space'),
    ]);
    await chat.openPanel('Subagents');
    expectTexts(['Reading the guide', 'Needs approval', 'No space']);
    expectOne(find.text('2 working · 1 failed · 3 subagents'));

    await tap(tester, find.byTooltip('Stop subagent'));
    expect(chat.actions, contains('stop subagent s'));
    chat.session.lineageUpdates.add(
      lineageOf(
        subagents: [agentOf('Scout', thread: 'scout', detail: 'Read')],
      ),
    );
    await tester.pumpAndSettle();
    expectTexts(['Read', '1 done · 1 subagent']);
  });

  testWidgets('a provider runs its own subagent, which takes no messages', (
    tester,
  ) async {
    final chat = await show(tester, [
      agentOf('Scout', thread: 'scout', stop: 's'),
    ], provider: true);
    await chat.openPanel('Subagents');
    await tap(tester, find.text('Scout'));
    expectNone(inside(_pane, find.byKey(const Key('composer'))));
    expectOne(inside(_pane, find.textContaining('Runs on its own')));
    await tap(tester, inside(_pane, find.byTooltip('Stop subagent')));
    expect(chat.actions, contains('stop subagent s'));
  });

  testWidgets('a subagent on another agent host opens there once Liquid is '
      'connected to it', (tester) async {
    final chat = await show(tester, [
      agentOf('Far', elsewhere: ('studio', 'env-studio', 'far')),
    ]);
    await chat.openPanel('Subagents');
    expectOne(find.text('on studio'));
    final studio = FakeAgentHost()
      ..environment = 'env-studio'
      ..threadList = [threadOf('far', title: 'Build it')];
    await chat.state.addHost('studio', studio);
    await chat.state.loadThreads();
    await tester.pumpAndSettle();
    expectOne(find.byTooltip('Build it\nOpen on studio'));
    await tap(tester, find.text('Build it').last);
    expect(studio.calls, contains('open far'));
    expect(chat.state.thread.key, (environment: 'env-studio', thread: 'far'));
  });
}
