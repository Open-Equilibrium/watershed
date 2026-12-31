import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/automation.dart';
import 'package:liquid/src/rust/api/hosts.dart';
import 'package:liquid/src/rust/api/session.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/workspace/row_agents.dart';

import 'agents_bench.dart';
import 'fake_backend.dart';
import 'row_agents_kit.dart';

void main() {
  for (final persistent in [false, true]) {
    testWidgets(
      'a restricted saved assignment requires a fresh configuration, persistent=$persistent',
      (tester) async {
        final b = await agentsBench(tester, agent: persistent);
        if (persistent) {
          b.host.agentList = [
            agentOf('builder', thread: 'earlier', permissions: .supervised),
          ];
          b.host.threadList = [threadOf('earlier', state: .completed)];
        } else {
          b.table.cameAlong(assignOf(permissions: .supervised));
        }
        b.press('r1');
        await settleStarts(tester);
        expect(b.of('r1')!.stage, RowStage.refused);
        expect(b.started, isEmpty);
        expect(b.host.session.calls, isEmpty);
        expect(b.startCalls.last, contains('new configuration'));
      },
    );
  }

  for (final agent in [false, true]) {
    for (final mode in [
      null,
      BridgePermissions.supervised,
      BridgePermissions.auto,
      BridgePermissions.autoAcceptEdits,
    ]) {
      testWidgets(
        'no escalation on reuse or retry with $mode and persistent=$agent',
        (tester) async {
          final b = await agentsBench(tester, agent: agent);
          if (agent) {
            b.host.agentList = [
              agentOf('builder', thread: 'earlier', permissions: .fullAccess),
            ];
          } else {
            b.table.accept('r1', 'earlier');
            b.table.cameAlong(assignOf(task: 'Check the fix'));
          }
          b.host.threadList = [threadOf('earlier', state: .completed)];
          final session = b.host.session..mode = mode;
          b.press('r1');
          await settleStarts(tester);
          for (var attempt = 0; attempt < 2; attempt++) {
            expect(session.mode, mode);
            expect(session.calls, isEmpty);
            expect(b.started, isEmpty);
            expect(b.of('r1')!.stage, RowStage.refused);
            if (attempt == 1) session.mode = .fullAccess;
            b.agents.retry(b.table.starts.single);
            await settleStarts(tester);
          }
          expect(session.calls.single, startsWith('send '));
          final opened = b.host.calls.where((call) => call.startsWith('open '));
          expect(opened.toSet(), {'open earlier'});
        },
      );
    }
  }

  testWidgets('an asked start becomes one thread with the step’s settings, '
      'and only then the row changes', (tester) async {
    final bench = await agentsBench(tester);
    bench.host.gitBackend.refList = [refOf('main', isDefault: true)];
    final start = bench.press('r1');
    expect(bench.table.workerOf('r1'), isNull);
    await settleStarts(tester);

    expect(bench.started.single, contains('Assignment: ${start.id}'));
    expect(bench.started.single, contains('opus'));
    expect(bench.started.single, contains('base=main'));
    expect(bench.started.single, contains('fullAccess'));
    expect(bench.started.single, endsWith('title=Ticket r1'));
    expect(bench.host.startRoots.single, '/work/acme-api');
    expect(bench.startCalls, ['send r1', 'accept r1']);
    expect(bench.table.workerOf('r1')!.thread, bench.host.startThreads.single);
  });

  testWidgets('the limit counts the rows of all Automations, also ones tried '
      'before', (tester) async {
    final bench = await agentsBench(tester);
    bench.table.refuse('r1', 'No model', thread: 'sent');
    bench.pressAll(4);
    bench.table
      ..switchTo(on: false)
      ..automate(assignOf(agent: true));
    bench.press('r5');
    bench.press('r6');
    await settleStarts(tester);
    expect(bench.started, isEmpty);
    expect(bench.agents.asking.value?.starts, hasLength(6));
  });

  testWidgets('a start on its way waits for the pairing it was sent over, and '
      'the pairing that holds the host is used over a refused one', (
    tester,
  ) async {
    final bench = await agentsBench(tester, linked: true);
    final claimant = FakeAgentHost()
      ..environment = desk
      ..pairing = 'link of a claimant';
    claimant.answered = () => claimant.access =
        bench.core.link(desk, over: claimant.pairing) ? .ready : .refused;
    await bench.session.addHost('claimant', claimant);
    bench.session.failHost('build-box', 'offline');
    bench.table.send('r1', 'thread-9', over: benchPairing);
    await bench.workspace.settled;
    await settleStarts(tester);
    expect(bench.of('r1')!.stage, RowStage.waiting);

    final again = FakeAgentHost()
      ..environment = desk
      ..pairing = benchPairing
      ..answered = (() => bench.core.link(desk));
    await bench.session.addHost('build-box', again);
    await settleStarts(tester);
    expect(bench.agents.accessOn(desk), BridgeHostAccess.ready);
  });

  testWidgets('a message made stale during host preparation is never sent', (
    tester,
  ) async {
    final bench = await agentsBench(tester);
    bench.host.fallbackFor = (_, _) {
      bench.table.switchTo(on: false);
      return null;
    };
    bench.press('r1');
    await settleStarts(tester);
    expect(bench.started, isEmpty);
    expect(bench.table.workerOf('r1'), isNull);
    expect(bench.table.starts, isEmpty);
  });

  testWidgets('a start waits for its host and stays ready after a failed send '
      'check', (tester) async {
    final bench = await agentsBench(tester, connected: false);
    bench.core.failures['send_starts'] = 'the disk is full';
    bench.press('r1');
    await settleStarts(tester);
    await bench.session.addHost(null, bench.host);
    await settleStarts(tester);
    expect(bench.table.starts.single.state, BridgeStartState.ready);
    bench.core.failures.clear();
    await tester.pump(RowAgents.again);
    await tester.pumpAndSettle();
    expect(bench.started, hasLength(1));

    bench.core.failures['confirm_starts'] = 'the disk is full';
    bench.press('r2');
    await settleStarts(tester);
    bench.core.failures.clear();
    await tester.pump(RowAgents.again);
    await tester.pumpAndSettle();
    expect(bench.started, hasLength(2));
  });

  testWidgets('a start the host never got is sent again under its thread, or a '
      'new one once that is archived', (tester) async {
    final bench = await agentsBench(tester);
    bench.table.accept('r1', 'earlier');
    bench.host.threadList = [threadOf('earlier', archived: true)];
    bench.send('r1', 'earlier');
    bench.send('r2', 'sent');
    await settleStarts(tester);
    expect(bench.host.startThreads, [isNot('earlier'), 'sent']);
  });

  testWidgets('a failed stop keeps the canceled start until the turn ends', (
    tester,
  ) async {
    final bench = await agentsBench(tester);
    final start = bench.send('r1', 'sent');
    bench.core.now((bridge) => bridge.cancelStart(start: start.id));
    bench.host
      ..threadList = [threadOf('sent', running: true)]
      ..session.turnList = [workTurn(1, .running, start.id)]
      ..session.failures['stop'] = 'host unavailable';
    await settleStarts(tester);
    expect(bench.table.starts, hasLength(1));
    bench.host.session.turnList = [workTurn(1, .aborted, start.id)];
    await tester.pump(RowAgents.again);
    await tester.pumpAndSettle();
  });

  testWidgets('a start waits for its linked host to answer, and a thread it '
      'started without access is not gone on with', (tester) async {
    final host = FakeAgentHost()
      ..access = .noLiq
      ..failures['answer'] = 'no answer';
    final bench = await agentsBench(tester, linked: true, host: host);
    host.failures['answer'] = 'no answer';
    bench.press('r1');
    await settleStarts(tester);
    expect(host.startThreads, isEmpty);
    await tester.pump(RowAgents.again);
    await settleStarts(tester);
    final first = host.startThreads.single;
    expect(host.callingThreads, isEmpty);
    final again = FakeAgentHost()
      ..environment = desk
      ..pairing = benchPairing
      ..answered = (() => bench.core.link(desk))
      ..threadList = [threadOf(first, state: .completed)];
    await bench.session.addHost('build-box', again);
    bench.press('r1');
    await settleStarts(tester);
    expect(again.callingThreads, [isNot(first)]);
  });

  testWidgets('a lost answer is looked up before anything is sent again', (
    tester,
  ) async {
    final bench = await agentsBench(tester);
    final start = bench.send('r1', 'sent');
    bench.host
      ..threadList = [threadOf('sent', running: true)]
      ..session.turnList = [workTurn(1, .running, start.id)];
    await settleStarts(tester);
    expect(bench.started, isEmpty);
    expect(bench.startCalls, ['accept r1']);
    bench.press('r2');
    bench.table.switchTo(on: false);
    await settleStarts(tester);
    expect(
      bench.notice.text,
      '“Assign a ticket” did not assign “Ticket r2”: the Automation was '
      'turned off.',
    );
  });

  testWidgets('a row goes on in its earlier thread with its own '
      'access, unless that thread is at work or archived', (tester) async {
    final bench = await agentsBench(tester);
    bench.table.accept('r1', 'earlier');
    bench.host.threadList = [threadOf('earlier', running: true)];
    bench.press('r1');
    await settleStarts(tester);
    expect(bench.startCalls, ['drop r1']);
    expect(
      bench.notice.text,
      allOf(contains('already working'), contains('Ticket r1')),
    );

    bench.host.threadList = [
      threadOf('earlier', state: .completed, updatedMs: 1),
    ];
    bench.host.session.mode = .fullAccess;
    bench.press('r1');
    await settleStarts(tester);
    expect(bench.started, isEmpty);
    expect(bench.host.session.mode, BridgePermissions.fullAccess);
    expect(
      bench.host.session.calls.where((call) => call.startsWith('send ')),
      hasLength(1),
    );
    await bench.session.loadThreads();
    await tester.pumpAndSettle();
    expect(
      bench.of('r1', bench.table.workerOf('r1'))!.stage,
      RowStage.starting,
    );

    bench.host.threadList = [threadOf('earlier', archived: true)];
    bench.press('r1');
    await settleStarts(tester);
    expect(bench.started, hasLength(1));
    expect(bench.host.startThreads.single, isNot('earlier'));
  });

  testWidgets('turns that could not be read are read again on time', (
    tester,
  ) async {
    final bench = await agentsBench(tester, agent: true);
    final first = bench.table.accept('r1', 'home');
    final second = bench.table.accept('r2', 'other');
    bench.host.threadList = [
      threadOf('home', running: true),
      threadOf('other'),
    ];
    await bench.session.loadThreads();
    final session = bench.host.session..failures['turns'] = 'timed out';
    bench.of('r1', first);
    await tester.pumpAndSettle();
    await tester.pump(RowAgents.again ~/ 2);
    session.failures['turns'] = 'timed out';
    bench.of('r2', second);
    await tester.pumpAndSettle();
    bench.agents.addListener(() => bench.of('r1', first));
    await tester.pump(RowAgents.again ~/ 2);
    await tester.pumpAndSettle();
    expect(session.reads['turns'], 3);
  });

  testWidgets('stopping a row never touches the turn of the next one', (
    tester,
  ) async {
    final bench = await agentsBench(tester, agent: true);
    final worker = bench.table.accept('r1', 'home');
    bench.host
      ..threadList = [threadOf('home', running: true)]
      ..session.turnList = [workTurn(1, .running, worker.assignment)];
    await bench.session.loadThreads();
    bench.of('r1', worker);
    await tester.pumpAndSettle();
    expect(bench.of('r1', worker)!.stage, RowStage.working);

    bench.host.session.turnList = [
      workTurn(1, .completed, worker.assignment),
      workTurn(2, .running, 'another row'),
    ];
    await bench.agents.stop(worker);
    expect(bench.host.session.calls, isNot(contains('stop')));
    expect(
      bench.notice.text,
      'Builder no longer works on this, so nothing was stopped.',
    );
    bench.host.session.turnList = [workTurn(1, .queued, worker.assignment)];
    await bench.agents.stop(worker);
    expect(bench.host.session.calls.last, 'cancel 1');
  });
}
