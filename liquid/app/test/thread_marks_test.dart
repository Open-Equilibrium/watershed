import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/git.dart';
import 'package:liquid/src/rust/api/session.dart';
import 'package:liquid/src/session/session_state.dart';

import 'chat_kit.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';

final _now = DateTime(2026, 3, 2, 12);
final _nowMs = _now.millisecondsSinceEpoch;

BridgeLinkedIssue _issue(String key, String title) => BridgeLinkedIssue(
  reference: BridgeIssueRef(
    projectId: 'p',
    tracker: 'github',
    host: 'github.com',
    scope: 'acme/api',
    key: key,
  ),
  source: 'manual',
  displayKey: key,
  title: title,
  url: 'https://example.test/$key',
);

void main() {
  Future<ChatBench> show(
    WidgetTester tester,
    List<BridgeThreadSummary> threads,
  ) => showChat(
    tester,
    open: null,
    size: const Size(1200, 800),
    clock: () => _now,
    threads: threads,
  );

  Finder inCard(String id, Finder finder) =>
      inside(find.byKey(Key('session-$id')), finder);

  testWidgets('a card tells running subagents, terminals and linked issues', (
    tester,
  ) async {
    await show(tester, [
      threadOf(
        'one',
        title: 'Fix login',
        issues: [_issue('#12', 'Login fails')],
        signals: signalsOf(subagents: 2, terminals: 1),
      ),
      threadOf(
        'two',
        title: 'Build the page',
        issues: [_issue('#1', 'One'), _issue('#2', 'Two')],
        signals: signalsOf(subagents: 1, terminals: 3),
      ),
      threadOf('three', title: 'Quiet one'),
    ]);
    expectOne(inCard('one', find.byTooltip('2 subagents running')));
    expectOne(inCard('one', find.byTooltip('1 terminal process running')));
    expectOne(inCard('one', find.byTooltip('Issue #12: Login fails')));
    expectOne(inCard('one', find.text('12')));
    expectOne(inCard('two', find.byTooltip('1 subagent running')));
    expectOne(inCard('two', find.byTooltip('3 terminal processes running')));
    expectOne(inCard('two', find.byTooltip('2 linked issues')));
    expectOne(inCard('two', find.text('+2')));
    expect(
      inCard('three', find.byTooltip(RegExp('running|issue'))),
      findsNothing,
    );
  });

  testWidgets('a thread that woke says so until it is opened', (tester) async {
    await show(tester, [
      threadOf(
        'timer',
        title: 'By time',
        visitedMs: _nowMs - 5000,
        placement: placementOf(snoozedUntilMs: _nowMs - 1000),
      ),
      threadOf(
        'hand',
        title: 'By a question',
        visitedMs: _nowMs - 5000,
        placement: placementOf(
          snoozedUntilMs: _nowMs + 90000,
          raisedHand: true,
          raisedMs: _nowMs - 1000,
        ),
      ),
      threadOf(
        'seen',
        title: 'Seen since',
        visitedMs: _nowMs - 500,
        placement: placementOf(snoozedUntilMs: _nowMs - 1000),
      ),
      threadOf(
        'failed',
        title: 'Failed since',
        state: BridgeThreadState.failed,
        placement: placementOf(snoozedUntilMs: _nowMs - 1000),
      ),
    ]);
    expectOne(inCard('timer', find.text('Woke')));
    expectOne(inCard('hand', find.text('Woke')));
    expect(inCard('seen', find.text('Woke')), findsNothing);
    expectOne(inCard('failed', find.text('Failed')));

    await tap(tester, find.text('By time'));
    await tester.pumpAndSettle();
    expect(inCard('timer', find.text('Woke')), findsNothing);
  });

  testWidgets(
    'the open thread tells the same state as any other while it runs',
    (tester) async {
      BridgeThreadSummary running(BridgeThreadState state) =>
          threadOf('one', title: 'Fix login', running: true, state: state);
      final bench = await show(tester, [running(BridgeThreadState.working)]);
      final turns = [runningTurn(1)];
      bench.host.session = FakeSession(id: 'one')
        ..current = snapshotOf(turns: turns)
        ..turnList = turns;
      await tap(tester, find.text('Fix login'));
      for (final (state, word) in [
        (BridgeThreadState.working, 'Working'),
        (BridgeThreadState.waiting, 'Waiting'),
        (BridgeThreadState.connecting, 'Connecting'),
      ]) {
        bench.host.announceThreads([running(state)]);
        await tester.pump(const Duration(milliseconds: 50));
        await tester.pump();
        expect(bench.state.thread.status.value, RunStatus.running);
        expectOne(inCard('one', find.text(word)));
      }
    },
  );

  testWidgets('threads of a lost agent host stay listed and those at work say '
      'whether it is tried again', (tester) async {
    final bench = await show(tester, [
      threadOf(
        'busy',
        title: 'Build the page',
        state: BridgeThreadState.working,
        running: true,
      ),
      threadOf(
        'asks',
        title: 'Fix login',
        state: BridgeThreadState.pendingApproval,
      ),
      threadOf('idle', title: 'Plan the week'),
    ]);
    bench.state.onHostLost = (_) => true;
    bench.state.failHost(null, 'offline');
    await tester.pumpAndSettle();
    expectOne(inCard('busy', find.text('Reconnecting')));
    expectOne(inCard('asks', find.text('Pending Approval')));
    expectOne(find.text('Plan the week'));
    expect(inCard('idle', find.text('Reconnecting')), findsNothing);

    bench.state.onHostLost = (_) => false;
    bench.state.failHost(null, 'refused');
    await tester.pumpAndSettle();
    expectOne(inCard('busy', find.text('Offline')));

    await bench.state.removeHost(null);
    await tester.pumpAndSettle();
    expect(find.text('Plan the week'), findsNothing);
  });

  testWidgets('a lost agent host keeps its open thread open and its persistent '
      'agents\' threads out of the list', (tester) async {
    final bench = await showChat(
      tester,
      open: 'idle',
      size: const Size(1200, 900),
      threads: [
        threadOf('idle', title: 'Plan the week'),
        threadOf('news', title: 'Daily news'),
      ],
      prepare: (host) => host.agentList = [agentOf('news-bot', thread: 'news')],
    );
    await bench.state.agents.load();
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('session-news')), findsNothing);

    bench.state.failHost(null, 'offline');
    await bench.state.agents.load();
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('session-news')), findsNothing);
    final idle = bench.state.recent.value.singleWhere(
      (listed) => listed.thread.id == 'idle',
    );
    expect(bench.state.isOpenThread(idle), isTrue);
    final notices = bench.state.notices.value.length;
    await tap(tester, find.byKey(const Key('session-idle')));
    expect(bench.state.notices.value, hasLength(notices));
  });
}
