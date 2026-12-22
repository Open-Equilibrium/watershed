import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/details.dart';

import 'chat_kit.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';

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
);

void main() {
  setUp(readPlainMarkdown);

  Future<ChatBench> show(WidgetTester tester, List<BridgeSubagent> agents) =>
      showChat(
        tester,
        prepare: (host) => host.session.family = lineageOf(subagents: agents),
      );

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
    await tap(tester, find.text('Scout'));
    expect(chat.host.calls, contains('open scout'));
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
