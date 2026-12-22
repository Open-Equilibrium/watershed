import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/chat_settings.dart';
import 'package:liquid/src/agent/side_chat.dart';
import 'package:liquid/src/rust/api/details.dart';
import 'package:liquid/src/session/session_state.dart';

import 'chat_kit.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';

final _pane = find.byType(SideChatPane);

BridgeSubagent agentOf(
  String key, {
  int depth = 0,
  String? thread,
  BridgeSubagentState state = BridgeSubagentState.done,
  BridgeSubagentAsk? ask,
  bool workflow = false,
  String? phase,
  String? detail,
  String? stop,
  (String, String, String)? elsewhere,
}) => BridgeSubagent(
  key: key,
  depth: depth,
  threadId: thread,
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
    List<BridgeSubagent> agents, {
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

  Future<void> metaTap(WidgetTester tester, Finder finder) async {
    await tester.sendKeyDownEvent(LogicalKeyboardKey.metaLeft);
    await tap(tester, finder);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.metaLeft);
  }

  testWidgets('the Subagents surface follows what each subagent does, and '
      'stops and opens it', (tester) async {
    const running = BridgeSubagentState.running;
    final chat = await show(tester, [
      agentOf(
        'Scout',
        thread: 'scout',
        state: running,
        detail: 'Reading the guide',
        stop: 's',
      ),
      agentOf(
        'Deep',
        depth: 1,
        state: running,
        ask: BridgeSubagentAsk.approval,
      ),
      agentOf('Check', state: BridgeSubagentState.failed, detail: 'No space'),
    ]);
    await chat.openPanel('Subagents');
    expectOne(find.text('Reading the guide'));
    expectOne(find.text('Needs approval'));
    expectOne(find.text('No space'));
    expectOne(find.text('2 working · 1 failed · 3 subagents'));

    await tap(tester, find.byTooltip('Stop subagent'));
    expect(chat.actions, contains('stop subagent s'));
    chat.session.lineageUpdates.add(
      lineageOf(
        subagents: [agentOf('Scout', thread: 'scout', detail: 'Read')],
      ),
    );
    await tester.pumpAndSettle();
    expectOne(find.text('Read'));
    expectOne(find.text('1 done · 1 subagent'));
  });

  testWidgets('a subagent opens beside the Chat with its state and Stop, and '
      'from there in the main view', (tester) async {
    final chat = await show(tester, [
      agentOf(
        'Scout',
        thread: 'scout',
        state: BridgeSubagentState.waiting,
        stop: 's',
      ),
    ]);
    await chat.openPanel('Subagents');
    await tap(tester, find.text('Scout'));
    expect(chat.state.thread.key.thread, 'thread-1');
    expect(chat.host.calls, contains('open scout'));
    expectOne(inside(_pane, find.text('Waiting')));
    expectOne(inside(_pane, find.byKey(const Key('composer'))));

    await tap(tester, inside(_pane, find.byTooltip('Stop subagent')));
    expect(chat.actions, contains('stop subagent s'));
    await tap(tester, find.byTooltip('Back to subagents'));
    expectNone(_pane);
    expectOne(find.text('1 working · 1 subagent'));
    await tap(tester, chat.tab('Scout'));
    await tap(tester, inside(_pane, find.byTooltip('Open in main view')));
    expect(chat.state.thread.key.thread, 'scout');
  });

  testWidgets('⌘-click and the menu open a subagent in the other place, which '
      'the setting names', (tester) async {
    final agents = [agentOf('Scout', thread: 'scout')];
    var chat = await show(tester, agents);
    await chat.openPanel('Subagents');
    await metaTap(tester, find.text('Scout'));
    expect(chat.state.thread.key.thread, 'scout');

    chat = await show(
      tester,
      agents,
      chat: ChatSettingsController(
        const ChatSettings(sideThreads: SideThreadPlace.main),
      ),
    );
    await chat.openPanel('Subagents');
    await metaTap(tester, find.text('Scout'));
    expectOne(_pane);
    await tap(tester, inside(_pane, find.byTooltip('Close')));
    await chat.choose('Scout', ['Open in side panel']);
    expectOne(_pane);
    expect(chat.state.thread.key.thread, 'thread-1');
    await tap(tester, chat.tab('Subagents'));
    await tap(tester, find.text('Scout').last);
    expect(chat.state.thread.key.thread, 'scout');
  });

  testWidgets('a provider runs its own subagent, which takes no messages', (
    tester,
  ) async {
    final chat = await show(tester, [
      agentOf('Scout', thread: 'scout'),
    ], provider: true);
    await chat.openPanel('Subagents');
    await tap(tester, find.text('Scout'));
    expectNone(inside(_pane, find.byKey(const Key('composer'))));
    expectOne(inside(_pane, find.textContaining('Runs on its own')));
  });

  testWidgets('a subagent on another agent host opens there once Liquid is '
      'connected to it', (tester) async {
    final chat = await show(tester, [
      agentOf('Far', elsewhere: ('studio', 'env-studio', 'far')),
    ]);
    await chat.openPanel('Subagents');
    expectOne(find.text('on studio'));
    expectOne(find.byTooltip('Far\nLiquid is not connected to studio.'));
    await tap(tester, find.text('Far'));
    expect(chat.state.thread.key.thread, 'thread-1');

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

  testWidgets('a workflow groups its agents by phase and folds', (
    tester,
  ) async {
    final chat = await show(tester, [
      agentOf('Review', workflow: true, state: BridgeSubagentState.running),
      agentOf('Survey', depth: 1, phase: 'Find'),
      agentOf(
        'Verify',
        depth: 1,
        phase: 'Prove',
        state: BridgeSubagentState.running,
      ),
    ]);
    await chat.openPanel('Subagents');
    expectNone(find.text('Survey'));
    expectOne(find.text('Verify'));
    await tap(tester, find.text('Find'));
    expectOne(find.text('Survey'));
    await tap(tester, find.byTooltip('Collapse Review'));
    expectNone(find.text('Prove'));
  });

  testWidgets('a thread without subagents does not offer the surface', (
    tester,
  ) async {
    final chat = await show(tester, const []);
    await chat.openPanel('Subagents');
    expectOne(find.text('Open a surface'));
  });
}
