import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/automation.dart';
import 'package:liquid/src/rust/api/session.dart';
import 'package:liquid/src/rust/api/thread.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/workspace/row_agents.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'fake_backend.dart';
import 'fake_workspace.dart';
import 'row_agents_kit.dart';

class _Bench {
  _Bench(this.host, this.fake, this.session, this.workspace, this.agents);

  final FakeAgentHost host;
  final FakeWorkspace fake;
  final SessionState session;
  final WorkspaceState workspace;
  final RowAgents agents;

  Iterable<String> get started =>
      host.calls.where((call) => call.startsWith('start '));

  Notice get notice => session.notice.value!;
}

Future<_Bench> _bench(WidgetTester tester, {bool connected = true}) async {
  final host = FakeAgentHost()..environment = desk;
  final session = SessionState(connected ? host : null);
  final fake = FakeWorkspace();
  final workspace = WorkspaceState(fake);
  await workspace.start();
  final agents = RowAgents(workspace, session);
  workspace.rowAgents = agents;
  workspace.notify = session.notify;
  await tester.pumpAndSettle();
  addTearDown(() async {
    agents.dispose();
    await workspace.dispose();
    await session.dispose();
  });
  return _Bench(host, fake, session, workspace, agents);
}

Future<void> _settle(WidgetTester tester) async {
  await tester.pump(RowAgents.burst);
  await tester.pumpAndSettle();
}

BridgeTurn _turn(int number, BridgeTurnStatus status, String assignment) =>
    turnOf(
      number,
      prompt: 'Row\nAssignment: $assignment\n\nTask',
      status: status,
    );

void main() {
  testWidgets('an asked start becomes one thread with the step’s settings, '
      'and only then the row changes', (tester) async {
    final bench = await _bench(tester);
    bench.host.gitBackend.refList = [refOf('main', isDefault: true)];
    bench.fake.ask([startOf('r1')]);
    await _settle(tester);

    expect(bench.started.single, contains('Assignment: m-r1'));
    expect(bench.started.single, contains('opus'));
    expect(bench.started.single, contains('base=main'));
    expect(bench.started.single, contains('supervised'));
    expect(bench.started.single, endsWith('title=Ticket r1'));
    expect(bench.host.startRoots.single, '/work/acme-api');
    expect(bench.fake.startCalls, ['send m-r1', 'accept m-r1']);
  });

  testWidgets('a start waits for its agent host and goes on when it answers', (
    tester,
  ) async {
    final bench = await _bench(tester, connected: false);
    bench.fake.ask([startOf('r1')]);
    await _settle(tester);
    expect(bench.fake.startCalls, isEmpty);
    expect(bench.agents.of('t', 'r1', null)!.stage, RowStage.waiting);

    await bench.session.addHost(null, bench.host);
    await _settle(tester);
    expect(bench.started, hasLength(1));
    expect(bench.agents.of('t', 'r1', null), isNull);
  });

  testWidgets('a lost answer is looked up before anything is sent again', (
    tester,
  ) async {
    final bench = await _bench(tester);
    bench.host
      ..threadList = [threadOf('sent', running: true)]
      ..session.turnList = [_turn(1, BridgeTurnStatus.running, 'm-r1')];
    bench.fake.ask([
      startOf('r1', thread: 'sent', state: BridgeStartState.sending),
    ]);
    await _settle(tester);
    expect(bench.started, isEmpty);
    expect(bench.fake.startCalls, ['accept m-r1']);
  });

  testWidgets('a start the host never got is sent again under its first '
      'thread', (tester) async {
    final bench = await _bench(tester);
    bench.fake.ask([
      startOf('r1', thread: 'sent', state: BridgeStartState.sending),
    ]);
    await _settle(tester);
    expect(bench.host.startThreads, ['sent']);
    expect(bench.fake.startCalls.last, 'accept m-r1');
  });

  testWidgets('a refused start says why, changes nothing and can be tried '
      'again', (tester) async {
    final bench = await _bench(tester);
    bench.host.openError = 'acme-api is no longer on This Mac.';
    bench.fake.ask([startOf('r1')]);
    await _settle(tester);
    expect(
      bench.notice.text,
      '“Assign a ticket” did not run: acme-api is no longer on This Mac. '
      'Nothing was changed.',
    );
    expect(bench.agents.of('t', 'r1', null)!.stage, RowStage.refused);
    expect(bench.fake.startCalls.last, startsWith('refuse m-r1'));

    final first = bench.host.startThreads.single;
    bench.host.openError = null;
    bench.notice.open!();
    await _settle(tester);
    expect(bench.host.startThreads, [first, first]);
    expect(bench.fake.startCalls.last, 'accept m-r1');
  });

  testWidgets('a row goes on in its earlier thread with the step’s '
      'permissions, unless that thread is at work or archived', (tester) async {
    final bench = await _bench(tester);
    bench.fake.previousWorker = workerOf('earlier');
    bench.host.threadList = [threadOf('earlier', running: true)];
    bench.fake.ask([startOf('r1')]);
    await _settle(tester);
    expect(bench.fake.startCalls, ['drop m-r1']);
    expect(bench.notice.text, 'An agent is already working on “Ticket r1”.');

    bench.host.threadList = [
      threadOf('earlier', state: BridgeThreadState.completed),
    ];
    bench.host.session.mode = BridgePermissions.fullAccess;
    bench.fake.ask([startOf('r1')]);
    await _settle(tester);
    expect(bench.started, isEmpty);
    expect(bench.host.session.calls, contains('permissions supervised'));
    expect(
      bench.host.session.calls.where((call) => call.startsWith('send ')),
      hasLength(1),
    );

    bench.host.threadList = [threadOf('earlier', archived: true)];
    bench.fake.ask([startOf('r1')]);
    await _settle(tester);
    expect(bench.started, hasLength(1));
    expect(bench.host.startThreads.single, isNot('earlier'));
  });

  testWidgets('a persistent agent gets the rows as messages in its own '
      'thread and keeps its own settings', (tester) async {
    final bench = await _bench(tester);
    bench.host.agentList = [agentOf('builder', thread: 'home')];
    bench.fake.ask([startOf('r1', agent: true), startOf('r2', agent: true)]);
    await _settle(tester);
    expect(bench.started, isEmpty);
    expect(bench.host.session.calls, [
      contains('send Row'),
      contains('send Row'),
    ]);
    expect(bench.fake.startCalls, [
      'send m-r1',
      'accept m-r1',
      'send m-r2',
      'accept m-r2',
    ]);

    bench.host.agentList = [];
    bench.fake.ask([startOf('r3', agent: true)]);
    await _settle(tester);
    expect(bench.fake.startCalls.last, contains('is no longer on This Mac'));
  });

  testWidgets('a row a persistent agent holds shows its own place in the '
      'queue', (tester) async {
    final bench = await _bench(tester);
    bench.host
      ..threadList = [threadOf('home', running: true)]
      ..session.turnList = [
        _turn(1, BridgeTurnStatus.completed, 'm-r1'),
        _turn(2, BridgeTurnStatus.running, 'm-r2'),
        _turn(3, BridgeTurnStatus.queued, 'm-r3'),
      ];
    await bench.session.loadThreads();
    RowWork work(String row) =>
        bench.agents.of('t', row, workerOf('home', row: row, agent: true))!;
    work('r1');
    await tester.pumpAndSettle();
    expect(work('r1').stage, RowStage.completed);
    expect(work('r2').stage, RowStage.working);
    expect((work('r3').stage, work('r3').ahead), (RowStage.queued, 1));

    await bench.agents.stop(work('r3').worker!);
    expect(bench.host.session.calls.last, 'cancel 3');
    await bench.agents.stop(work('r2').worker!);
    expect(bench.host.session.calls.last, 'stop');
  });

  testWidgets('stopping a row never touches the turn of the next one', (
    tester,
  ) async {
    final bench = await _bench(tester);
    bench.host
      ..threadList = [threadOf('home', running: true)]
      ..session.turnList = [_turn(1, BridgeTurnStatus.running, 'm-r1')];
    await bench.session.loadThreads();
    final worker = workerOf('home', agent: true);
    bench.agents.of('t', 'r1', worker);
    await tester.pumpAndSettle();
    expect(bench.agents.of('t', 'r1', worker)!.stage, RowStage.working);

    bench.host.session.turnList = [
      _turn(1, BridgeTurnStatus.completed, 'm-r1'),
      _turn(2, BridgeTurnStatus.running, 'm-r2'),
    ];
    await bench.agents.stop(worker);
    expect(bench.host.session.calls, isNot(contains('stop')));
    expect(
      bench.notice.text,
      'Builder no longer works on this row, so nothing was stopped.',
    );
  });

  testWidgets('more than five rows ask before the first start', (tester) async {
    final bench = await _bench(tester);
    bench.fake.ask([for (var row = 1; row <= 7; row++) startOf('r$row')]);
    await _settle(tester);
    expect(bench.started, isEmpty);
    expect(bench.agents.asking.value!.starts, hasLength(7));

    bench.agents.asking.value!.assign(RowAgents.askAbove);
    await _settle(tester);
    expect(bench.started, hasLength(5));
    expect(bench.fake.startCalls, containsAll(['drop m-r6', 'drop m-r7']));
    expect(bench.agents.asking.value, isNull);

    bench.fake.ask([startOf('r8')]);
    await _settle(tester);
    expect(bench.started, hasLength(6));
  });

  testWidgets('rows a person declined are not asked about again', (
    tester,
  ) async {
    final bench = await _bench(tester);
    final asked = <int>[];
    bench.agents.asking.addListener(() {
      if (bench.agents.asking.value case final many?) {
        asked.add(many.starts.length);
      }
    });
    bench.fake.ask([for (var row = 1; row <= 12; row++) startOf('r$row')]);
    await _settle(tester);
    bench.agents.asking.value!.assign(RowAgents.askAbove);
    await _settle(tester);
    expect(asked, [12]);
    expect(bench.started, hasLength(5));
    expect(bench.fake.startList, isEmpty);
  });

  testWidgets('rows a person declined never start by themselves, even when '
      'the answer could not be saved', (tester) async {
    final bench = await _bench(tester);
    bench.fake.ask([for (var row = 1; row <= 7; row++) startOf('r$row')]);
    await _settle(tester);
    bench.fake.declineError = 'the disk is full';
    bench.agents.asking.value!.assign(RowAgents.askAbove);
    await _settle(tester);
    expect(bench.notice.text, contains('the disk is full'));
    expect(bench.started, isEmpty);

    await bench.agents.cancel(bench.agents.of('t', 'r1', null)!.start!);
    await bench.agents.cancel(bench.agents.of('t', 'r2', null)!.start!);
    await tester.pump(RowAgents.again);
    await tester.pumpAndSettle();
    expect(bench.started, isEmpty);
    expect(bench.agents.asking.value!.starts, hasLength(5));

    bench.fake.declineError = null;
    bench.agents.asking.value!.assign(0);
    await _settle(tester);
    await tester.pump(RowAgents.again);
    await tester.pumpAndSettle();
    expect(bench.fake.startList, isEmpty);
    expect(bench.started, isEmpty);
  });

  testWidgets('a row that goes on in its earlier thread is not called '
      'completed before the agent began', (tester) async {
    final bench = await _bench(tester);
    final said = <String>[];
    bench.agents.announce = said.add;
    Future<void> goes(BridgeThreadState state, int updatedMs) async {
      bench.host.threadList = [
        threadOf(
          'earlier',
          state: state,
          running: state == BridgeThreadState.working,
          updatedMs: updatedMs,
        ),
      ];
      await bench.session.loadThreads();
      await tester.pumpAndSettle();
    }

    bench.fake.previousWorker = workerOf('earlier', row: 'before');
    await goes(BridgeThreadState.completed, 1);
    bench.fake.ask([startOf('r1')]);
    await _settle(tester);
    expect(bench.fake.startCalls.last, 'accept m-r1');
    expect(said, isEmpty);
    RowWork work() => bench.agents.of('t', 'r1', workerOf('earlier'))!;
    expect((work().stage, work().busy), (RowStage.starting, true));

    await goes(BridgeThreadState.working, 2);
    expect(work().stage, RowStage.working);
    await goes(BridgeThreadState.completed, 3);
    expect(said, ['“Ticket r1”: Completed']);
  });

  testWidgets('rows whose first start failed count towards the question too', (
    tester,
  ) async {
    final bench = await _bench(tester);
    bench.fake.ask([
      for (var row = 1; row <= 6; row++) startOf('r$row', thread: 'sent $row'),
    ]);
    await _settle(tester);
    expect(bench.started, isEmpty);
    expect(bench.agents.asking.value!.starts, hasLength(6));
  });

  testWidgets('an answer that could not be saved is asked for again', (
    tester,
  ) async {
    final bench = await _bench(tester);
    bench.fake.startsError = 'the disk is full';
    bench.fake.ask([startOf('r1')]);
    await _settle(tester);
    expect(bench.started, isEmpty);
    expect(bench.notice.text, contains('the disk is full'));
    bench.fake.startsError = null;
    await tester.pump(RowAgents.again);
    await tester.pumpAndSettle();
    expect(bench.started, hasLength(1));
  });

  testWidgets('a start canceled while the host takes it stops its own turn '
      'and leaves the row alone', (tester) async {
    final bench = await _bench(tester);
    final gate = bench.host.gates['start'] = Completer<void>();
    bench.fake.ask([startOf('r1')]);
    await _settle(tester);
    final start = bench.agents.of('t', 'r1', null)!.start!;
    expect(start.state, BridgeStartState.sending);
    await bench.agents.cancel(start);
    await tester.pump();
    expect(bench.agents.of('t', 'r1', null)!.stage, RowStage.canceling);

    bench.host
      ..threadList = [threadOf(bench.host.startThreads.single, running: true)]
      ..session.turnList = [_turn(1, BridgeTurnStatus.running, 'm-r1')];
    gate.complete();
    await _settle(tester);
    expect(bench.host.session.calls, contains('stop'));
    expect(bench.fake.startCalls.last, 'drop m-r1');
    expect(bench.fake.startList, isEmpty);
    expect(
      bench.notice.text,
      'An agent had already taken “Ticket r1” and was stopped. '
      'The row was not changed.',
    );
  });

  testWidgets('a start canceled before a restart is settled once its host '
      'answers', (tester) async {
    final bench = await _bench(tester, connected: false);
    bench.fake.ask([
      startOf('r1', thread: 'sent', state: BridgeStartState.canceled),
    ]);
    await _settle(tester);
    expect(bench.agents.of('t', 'r1', null)!.stage, RowStage.canceling);
    await bench.session.addHost(null, bench.host);
    await _settle(tester);
    expect(bench.fake.startCalls, ['drop m-r1']);
    expect(bench.started, isEmpty);
  });

  testWidgets('what a row waits for or ended with is said once', (
    tester,
  ) async {
    final bench = await _bench(tester);
    final said = <String>[];
    bench.agents.announce = said.add;
    Future<void> goes(BridgeThreadState state) async {
      bench.host.threadList = [
        threadOf(
          'sent',
          state: state,
          running: state == BridgeThreadState.working,
        ),
        threadOf('old', state: BridgeThreadState.completed),
      ];
      await bench.session.loadThreads();
      await tester.pumpAndSettle();
      bench.agents.follow('t', 'r0', workerOf('old', row: 'r0'), 'Ticket r0');
    }

    await goes(BridgeThreadState.working);
    bench.agents.follow(
      't',
      'r1',
      workerOf('sent', row: 'before'),
      'Ticket r1',
    );
    expect(said, isEmpty);
    await goes(BridgeThreadState.pendingApproval);
    await goes(BridgeThreadState.pendingApproval);
    expect(said, ['“Ticket r1”: Pending Approval']);
    await goes(BridgeThreadState.working);
    await goes(BridgeThreadState.awaitingInput);
    await goes(BridgeThreadState.failed);
    await goes(BridgeThreadState.working);
    await goes(BridgeThreadState.completed);
    expect(said.skip(1), [
      '“Ticket r1”: Awaiting Input',
      '“Ticket r1”: Failed',
      '“Ticket r1”: Completed',
    ]);

    bench.host.openError = 'No model';
    bench.fake.ask([startOf('r1')]);
    await _settle(tester);
    expect(said.last, '“Ticket r1”: Didn’t start');
    expect(said, hasLength(5));
    bench.agents.dismiss(bench.agents.of('t', 'r1', null)!.start!);
    await tester.pumpAndSettle();
    expect(said, hasLength(5));
  });

  testWidgets('a start that no longer applies is dropped and says why', (
    tester,
  ) async {
    final bench = await _bench(tester);
    bench.fake
      ..staleStart = 'the Automation was turned off'
      ..ask([startOf('r1')]);
    await _settle(tester);
    expect(bench.fake.startCalls, ['drop m-r1']);
    expect(
      bench.notice.text,
      '“Assign a ticket” did not assign “Ticket r1”: the Automation was '
      'turned off.',
    );
  });

  testWidgets('taking the run back offers to stop the thread that goes on', (
    tester,
  ) async {
    final bench = await _bench(tester);
    bench.fake.ask([startOf('r1')]);
    await _settle(tester);
    bench.host.threadList = [
      threadOf(bench.host.startThreads.single, running: true),
    ];
    bench.host.session.turnList = [_turn(1, BridgeTurnStatus.running, 'm-r1')];
    await bench.session.loadThreads();
    bench.agents.reverted(['run m-r1']);
    expect(bench.notice.openLabel, 'Stop');
    bench.notice.open!();
    await tester.pumpAndSettle();
    expect(bench.host.session.calls, contains('stop'));
  });
}
