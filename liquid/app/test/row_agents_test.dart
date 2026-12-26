import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/automation.dart';
import 'package:liquid/src/rust/api/hosts.dart';
import 'package:liquid/src/rust/api/session.dart';
import 'package:liquid/src/rust/api/thread.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/workspace/row_agents.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'core_workspace.dart';
import 'fake_backend.dart';
import 'row_agents_kit.dart';

const _steps = {
  'send_start': 'send',
  'unsend_start': 'unsend',
  'accept_start': 'accept',
  'refuse_start': 'refuse',
  'retry_start': 'retry',
  'cancel_start': 'cancel',
  'drop_start': 'drop',
};

const _pairing = 'link of $desk';

class _Bench(
  final FakeAgentHost host,
  final CoreWorkspace core,
  final AssigningTable table,
  final SessionState session,
  final WorkspaceState workspace,
  final RowAgents agents,
) {
  final _rows = <String, String>{};

  Iterable<String> get started =>
      host.calls.where((call) => call.startsWith('start '));

  Notice get notice => session.notice.value!;

  BridgeStart press(String row) => _named(row, table.press(row));

  BridgeStart send(String row, String thread) =>
      _named(row, table.send(row, thread));

  BridgeStart _named(String row, BridgeStart start) {
    _rows[start.id] = row;
    return start;
  }

  void pressAll(int count) {
    for (var row = 1; row <= count; row++) {
      press('r$row');
    }
  }

  RowWork? of(String row, [BridgeWorker? worker]) =>
      agents.of(table.table, table.rowOf(row), worker);

  List<String> get startCalls => [
    for (final (:name, :args) in core.calls)
      if (_steps[name] case final step?)
        [step, _rows[args['start']], ?args['reason']].join(' ')
      else if (name == 'confirm_starts')
        for (final start in args['declined'] as List) 'drop ${_rows[start]}',
  ];
}

Future<_Bench> _bench(
  WidgetTester tester, {
  bool connected = true,
  bool agent = false,
  bool linked = false,
  FakeAgentHost? host,
}) async {
  final at = (host ?? FakeAgentHost())..environment = desk;
  final session = SessionState(connected && !linked ? at : null);
  final core = CoreWorkspace();
  BridgeApplied change(BridgeMutation mutation) =>
      core.now((bridge) => bridge.apply(mutation: mutation));
  final area = change(mutation(.createArea, text: 'Product')).area;
  final tickets = change(mutation(.createTable, area: area, text: 'Tickets'))
      .block!;
  change(
    mutation(
      .addField,
      block: tickets,
      last: true,
      text: 'Assign',
      fieldKind: .button,
    ),
  );
  void link() => core.link(desk, liq: at.access == .noLiq ? null : '/bin/liq');
  if (linked) link();
  final table = AssigningTable(core, tickets)
    ..automate(
      assignOf(
        agent: agent,
        hostName: linked ? 'Build server' : 'This Mac',
        role: linked ? canView : null,
        area: linked ? area : null,
      ),
    );
  if (linked) {
    at
      ..pairing = _pairing
      ..answered = link;
    await session.addHost('build-box', at);
  }
  final workspace = WorkspaceState(core.bridge);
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
  return _Bench(at, core, table, session, workspace, agents);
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
    final start = bench.press('r1');
    expect(bench.table.workerOf('r1'), isNull);
    await _settle(tester);

    expect(bench.started.single, contains('Assignment: ${start.id}'));
    expect(bench.started.single, contains('opus'));
    expect(bench.started.single, contains('base=main'));
    expect(bench.started.single, contains('supervised'));
    expect(bench.started.single, endsWith('title=Ticket r1'));
    expect(bench.host.startRoots.single, '/work/acme-api');
    expect(bench.startCalls, ['send r1', 'accept r1']);
    expect(bench.table.workerOf('r1')!.thread, bench.host.startThreads.single);
  });

  testWidgets('a start waits for its agent host and goes on when it answers', (
    tester,
  ) async {
    final bench = await _bench(tester, connected: false);
    bench.press('r1');
    await _settle(tester);
    expect(bench.startCalls, isEmpty);
    expect(bench.of('r1')!.stage, RowStage.waiting);

    await bench.session.addHost(null, bench.host);
    await _settle(tester);
    expect(bench.started, hasLength(1));
    expect(bench.of('r1'), isNull);
  });

  testWidgets('a lost answer is looked up before anything is sent again', (
    tester,
  ) async {
    final bench = await _bench(tester);
    final start = bench.send('r1', 'sent');
    bench.host
      ..threadList = [threadOf('sent', running: true)]
      ..session.turnList = [_turn(1, .running, start.id)];
    await _settle(tester);
    expect(bench.started, isEmpty);
    expect(bench.startCalls, ['accept r1']);
  });

  testWidgets('a start the host never got is sent again under its first '
      'thread', (tester) async {
    final bench = await _bench(tester);
    bench.send('r1', 'sent');
    await _settle(tester);
    expect(bench.host.startThreads, ['sent']);
    expect(bench.startCalls.last, 'accept r1');
  });

  testWidgets('a start the host never got goes to a new thread once its '
      'earlier one is archived', (tester) async {
    final bench = await _bench(tester);
    bench.table.accept('r1', 'earlier');
    bench.host.threadList = [threadOf('earlier', archived: true)];
    bench.send('r1', 'earlier');
    await _settle(tester);
    expect(bench.host.startThreads.single, isNot('earlier'));
    expect(bench.startCalls, ['unsend r1', 'send r1', 'accept r1']);
  });

  testWidgets('a refused start says why, changes nothing and can be tried '
      'again', (tester) async {
    final bench = await _bench(tester);
    bench.host.openError = 'acme-api is no longer on This Mac.';
    bench.press('r1');
    await _settle(tester);
    expect(
      bench.notice.text,
      '“Assign a ticket” did not run: acme-api is no longer on This Mac. '
      'Nothing was changed.',
    );
    expect(bench.of('r1')!.stage, RowStage.refused);
    expect(bench.startCalls.last, startsWith('refuse r1'));

    final first = bench.host.startThreads.single;
    bench.host.openError = null;
    bench.notice.open!();
    await _settle(tester);
    expect(bench.host.startThreads, [first, first]);
    expect(bench.startCalls.last, 'accept r1');
  });

  testWidgets('a row goes on in its earlier thread with the step’s '
      'permissions, unless that thread is at work or archived', (tester) async {
    final bench = await _bench(tester);
    bench.table.accept('r1', 'earlier');
    bench.host.threadList = [threadOf('earlier', running: true)];
    bench.press('r1');
    await _settle(tester);
    expect(bench.startCalls, ['drop r1']);
    expect(bench.notice.text, 'An agent is already working on “Ticket r1”.');

    bench.host.threadList = [threadOf('earlier', state: .completed)];
    bench.host.session.mode = .fullAccess;
    bench.press('r1');
    await _settle(tester);
    expect(bench.started, isEmpty);
    expect(bench.host.session.calls, contains('permissions supervised'));
    expect(
      bench.host.session.calls.where((call) => call.startsWith('send ')),
      hasLength(1),
    );

    bench.host.threadList = [threadOf('earlier', archived: true)];
    bench.press('r1');
    await _settle(tester);
    expect(bench.started, hasLength(1));
    expect(bench.host.startThreads.single, isNot('earlier'));
  });

  testWidgets('a persistent agent gets the rows as messages in its own '
      'thread and keeps its own settings', (tester) async {
    final bench = await _bench(tester, agent: true);
    bench.host.agentList = [agentOf('builder', thread: 'home')];
    final [first, second] = [bench.press('r1'), bench.press('r2')];
    await _settle(tester);
    expect(bench.started, isEmpty);
    expect(bench.host.session.calls, [
      allOf(startsWith('send '), contains('Assignment: ${first.id}')),
      allOf(startsWith('send '), contains('Assignment: ${second.id}')),
    ]);
    expect(bench.startCalls, ['send r1', 'accept r1', 'send r2', 'accept r2']);

    bench.host.agentList = [];
    bench.press('r3');
    await _settle(tester);
    expect(bench.startCalls.last, contains('is no longer on This Mac'));
  });

  testWidgets('a row a persistent agent holds shows its own place in the '
      'queue', (tester) async {
    final bench = await _bench(tester, agent: true);
    final workers = {
      for (final row in ['r1', 'r2', 'r3'])
        row: bench.table.accept(row, 'home'),
    };
    bench.host
      ..threadList = [threadOf('home', running: true)]
      ..session.turnList = [
        _turn(1, .completed, workers['r1']!.assignment),
        _turn(2, .running, workers['r2']!.assignment),
        _turn(3, .queued, workers['r3']!.assignment),
      ];
    await bench.session.loadThreads();
    RowWork work(String row) => bench.of(row, workers[row])!;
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

  testWidgets('turns that could not be read are read again', (tester) async {
    final bench = await _bench(tester, agent: true);
    final worker = bench.table.accept('r1', 'home');
    bench.host
      ..threadList = [threadOf('home', running: true)]
      ..session.failures['turns'] = 'timed out'
      ..session.turnList = [_turn(1, .running, worker.assignment)];
    await bench.session.loadThreads();
    bench.of('r1', worker);
    await tester.pumpAndSettle();
    expect(bench.of('r1', worker)!.stage, RowStage.unknown);
    await tester.pumpAndSettle();
    expect(bench.host.session.reads['turns'], 1);

    bench.agents.addListener(() => bench.of('r1', worker));
    await tester.pump(RowAgents.again);
    await tester.pumpAndSettle();
    expect(bench.of('r1', worker)!.stage, RowStage.working);
    expect(bench.host.session.reads['turns'], 2);
  });

  testWidgets('a failed read of turns is not put off by later failures and '
      'ends once its thread changes', (tester) async {
    final bench = await _bench(tester, agent: true);
    final [first, second] = [
      bench.table.accept('r1', 'home'),
      bench.table.accept('r2', 'other'),
    ];
    final session = bench.host.session;
    final half = RowAgents.again ~/ 2;
    Future<void> fails(String row, BridgeWorker worker) async {
      session.failures['turns'] = 'timed out';
      bench.of(row, worker);
      await tester.pumpAndSettle();
      expect(session.failures, isEmpty);
    }

    bench.host.threadList = [
      threadOf('home', running: true),
      threadOf('other'),
    ];
    await bench.session.loadThreads();
    await fails('r1', first);
    await tester.pump(half);
    await fails('r2', second);
    void ask() => bench.of('r1', first);
    bench.agents.addListener(ask);
    await tester.pump(half);
    await tester.pumpAndSettle();
    expect(session.reads['turns'], 3);
    bench.agents.removeListener(ask);

    await fails('r2', second);
    bench.of('r2', second);
    await tester.pumpAndSettle();
    expect(session.reads['turns'], 4);
    bench.host.threadList = [threadOf('other', running: true)];
    await bench.session.loadThreads();
    bench.of('r2', second);
    await tester.pumpAndSettle();
    expect(session.reads['turns'], 5);
    await tester.pump(RowAgents.again);
  });

  testWidgets('stopping a row never touches the turn of the next one', (
    tester,
  ) async {
    final bench = await _bench(tester, agent: true);
    final worker = bench.table.accept('r1', 'home');
    bench.host
      ..threadList = [threadOf('home', running: true)]
      ..session.turnList = [_turn(1, .running, worker.assignment)];
    await bench.session.loadThreads();
    bench.of('r1', worker);
    await tester.pumpAndSettle();
    expect(bench.of('r1', worker)!.stage, RowStage.working);

    bench.host.session.turnList = [
      _turn(1, .completed, worker.assignment),
      _turn(2, .running, 'another row'),
    ];
    await bench.agents.stop(worker);
    expect(bench.host.session.calls, isNot(contains('stop')));
    expect(
      bench.notice.text,
      'Builder no longer works on this, so nothing was stopped.',
    );
  });

  testWidgets('more than five rows ask before the first start', (tester) async {
    final bench = await _bench(tester);
    bench.pressAll(7);
    await _settle(tester);
    expect(bench.started, isEmpty);
    expect(bench.agents.asking.value!.starts, hasLength(7));

    bench.agents.asking.value!.assign(RowAgents.askAbove);
    await _settle(tester);
    expect(bench.started, hasLength(5));
    expect(bench.startCalls, containsAll(['drop r6', 'drop r7']));
    expect(bench.agents.asking.value, isNull);

    bench.press('r8');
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
    bench.pressAll(12);
    await _settle(tester);
    bench.agents.asking.value!.assign(RowAgents.askAbove);
    await _settle(tester);
    expect(asked, [12]);
    expect(bench.started, hasLength(5));
    expect(bench.table.starts, isEmpty);
  });

  testWidgets('rows a person declined never start by themselves, even when '
      'the answer could not be saved', (tester) async {
    final bench = await _bench(tester);
    bench.pressAll(7);
    await _settle(tester);
    bench.core.failures['confirm_starts'] = 'the disk is full';
    bench.agents.asking.value!.assign(RowAgents.askAbove);
    await _settle(tester);
    expect(bench.notice.text, contains('the disk is full'));
    expect(bench.started, isEmpty);

    await bench.agents.cancel(bench.of('r1')!.start!);
    await bench.agents.cancel(bench.of('r2')!.start!);
    await tester.pump(RowAgents.again);
    await tester.pumpAndSettle();
    expect(bench.started, isEmpty);
    expect(bench.agents.asking.value!.starts, hasLength(5));

    bench.core.failures.clear();
    bench.agents.asking.value!.assign(0);
    await _settle(tester);
    await tester.pump(RowAgents.again);
    await tester.pumpAndSettle();
    expect(bench.table.starts, isEmpty);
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
          running: state == .working,
          updatedMs: updatedMs,
        ),
      ];
      await bench.session.loadThreads();
      await tester.pumpAndSettle();
    }

    bench.table.accept('r1', 'earlier');
    await goes(.completed, 1);
    bench.press('r1');
    await _settle(tester);
    expect(bench.startCalls.last, 'accept r1');
    expect(said, isEmpty);
    RowWork work() => bench.of('r1', bench.table.workerOf('r1'))!;
    expect((work().stage, work().busy), (RowStage.starting, true));

    await goes(.working, 2);
    expect(work().stage, RowStage.working);
    await goes(.completed, 3);
    expect(said, ['“Ticket r1”: Completed']);
  });

  testWidgets('rows whose first start failed count towards the question too', (
    tester,
  ) async {
    final bench = await _bench(tester);
    for (var row = 1; row <= 6; row++) {
      bench.table.refuse('r$row', 'No model', thread: 'sent $row');
    }
    bench.pressAll(6);
    await _settle(tester);
    expect(bench.started, isEmpty);
    expect(bench.agents.asking.value!.starts, hasLength(6));
  });

  testWidgets('an answer that could not be saved is asked for again', (
    tester,
  ) async {
    final bench = await _bench(tester);
    bench.core.failures['confirm_starts'] = 'the disk is full';
    bench.press('r1');
    await _settle(tester);
    expect(bench.started, isEmpty);
    expect(bench.notice.text, contains('the disk is full'));
    bench.core.failures.clear();
    await tester.pump(RowAgents.again);
    await tester.pumpAndSettle();
    expect(bench.started, hasLength(1));
  });

  testWidgets('a start canceled while the host takes it stops its own turn '
      'and leaves the row alone', (tester) async {
    final bench = await _bench(tester);
    final gate = bench.host.gates['start'] = Completer<void>();
    bench.press('r1');
    await _settle(tester);
    final start = bench.of('r1')!.start!;
    expect(start.state, BridgeStartState.sending);
    await bench.agents.cancel(start);
    await tester.pump();
    expect(bench.of('r1')!.stage, RowStage.canceling);

    bench.host
      ..threadList = [threadOf(bench.host.startThreads.single, running: true)]
      ..session.turnList = [_turn(1, .running, start.id)];
    gate.complete();
    await _settle(tester);
    expect(bench.host.session.calls, contains('stop'));
    expect(bench.startCalls.last, 'drop r1');
    expect(bench.table.starts, isEmpty);
    expect(
      bench.notice.text,
      'An agent had already taken “Ticket r1” and was stopped. '
      'The row was not changed.',
    );
  });

  testWidgets('a start canceled before a restart is settled once its host '
      'answers', (tester) async {
    final bench = await _bench(tester, connected: false);
    final start = bench.send('r1', 'sent');
    bench.core.now((bridge) => bridge.cancelStart(start: start.id));
    await _settle(tester);
    expect(bench.of('r1')!.stage, RowStage.canceling);
    await bench.session.addHost(null, bench.host);
    await _settle(tester);
    expect(bench.startCalls, ['drop r1']);
    expect(bench.started, isEmpty);
  });

  testWidgets('what a row waits for or ended with is said once', (
    tester,
  ) async {
    final bench = await _bench(tester);
    final said = <String>[];
    bench.agents.announce = said.add;
    final workers = {
      'r0': bench.table.accept('r0', 'old'),
      'r1': bench.table.accept('r1', 'sent'),
    };
    void follow(String row) => bench.agents.follow(
      bench.table.table,
      bench.table.rowOf(row),
      workers[row],
      'Ticket $row',
    );
    Future<void> goes(BridgeThreadState state) async {
      bench.host.threadList = [
        threadOf('sent', state: state, running: state == .working),
        threadOf('old', state: .completed),
      ];
      await bench.session.loadThreads();
      await tester.pumpAndSettle();
      follow('r0');
    }

    await goes(.working);
    follow('r1');
    expect(said, isEmpty);
    await goes(.pendingApproval);
    await goes(.pendingApproval);
    expect(said, ['“Ticket r1”: Pending Approval']);
    await goes(.working);
    await goes(.awaitingInput);
    await goes(.failed);
    await goes(.working);
    await goes(.completed);
    expect(said.skip(1), [
      '“Ticket r1”: Awaiting Input',
      '“Ticket r1”: Failed',
      '“Ticket r1”: Completed',
    ]);

    bench.host.openError = 'No model';
    bench.press('r2');
    await _settle(tester);
    expect(said.last, '“Ticket r2”: Didn’t start');
    expect(said, hasLength(5));
    bench.agents.dismiss(bench.of('r2')!.start!);
    await tester.pumpAndSettle();
    expect(said, hasLength(5));
  });

  testWidgets('a start that no longer applies is dropped and says why', (
    tester,
  ) async {
    final bench = await _bench(tester);
    bench.press('r1');
    bench.table.switchTo(on: false);
    await _settle(tester);
    expect(bench.startCalls, ['drop r1']);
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
    final start = bench.press('r1');
    await _settle(tester);
    bench.host.threadList = [
      threadOf(bench.host.startThreads.single, running: true),
    ];
    bench.host.session.turnList = [_turn(1, .running, start.id)];
    await bench.session.loadThreads();
    final [run, ...] = bench.core.entries();
    await bench.workspace.revertChanges(run.actions);
    expect(bench.table.workerOf('r1'), isNull);
    expect(bench.notice.openLabel, 'Stop');
    bench.notice.open!();
    await tester.pumpAndSettle();
    expect(bench.host.session.calls, contains('stop'));
  });

  testWidgets('a thread with access on a linked host passes its calls on, and '
      'the grant belongs to that link', (tester) async {
    final bench = await _bench(tester, linked: true);
    expect(bench.host.reads['answer'], 1);
    bench.press('r1');
    await _settle(tester);
    final thread = bench.host.startThreads.single;
    expect(bench.host.callingThreads, [thread]);
    expect(bench.started.single, contains('"/bin/liq" help workspace'));
    final grant = bench.core.grants.single;
    expect((grant.thread, grant.linked), (thread, true));
    expect(
      (grant.state, grant.hostName),
      (BridgeGrantState.allowed, 'Build server'),
    );

    bench.host.threadList = [threadOf(thread, state: .completed)];
    bench.press('r1');
    await _settle(tester);
    expect(bench.started, hasLength(1), reason: 'it goes on in its thread');
    expect(bench.host.reads['answer'], 1);
  });

  testWidgets('a linked host without liq gets the row, and the next one goes '
      'to a new thread once it has it', (tester) async {
    final host = FakeAgentHost()..access = .noLiq;
    final bench = await _bench(tester, linked: true, host: host);
    bench.press('r1');
    await _settle(tester);
    final first = host.startThreads.single;
    expect(host.callingThreads, isEmpty);
    expect(bench.core.grants, isEmpty);
    expect(bench.table.workerOf('r1')!.thread, first);

    final again = FakeAgentHost()
      ..environment = desk
      ..pairing = _pairing
      ..answered = (() => bench.core.link(desk))
      ..threadList = [threadOf(first, running: true)];
    await bench.session.addHost('build-box', again);
    bench.press('r1');
    await _settle(tester);
    expect(bench.notice.text, 'An agent is already working on “Ticket r1”.');
    again.threadList = [threadOf(first, state: .completed)];
    bench.press('r1');
    await _settle(tester);
    expect(again.startThreads, hasLength(1));
    expect(again.callingThreads, [isNot(first)]);
    expect(bench.core.grants.single.thread, again.callingThreads.single);
  });

  testWidgets('a start waits until its linked host was asked whether it passes '
      'calls on', (tester) async {
    final host = FakeAgentHost()..failures['answer'] = 'no answer';
    final bench = await _bench(tester, linked: true, host: host);
    host.failures['answer'] = 'no answer';
    bench.press('r1');
    await _settle(tester);
    expect(host.startThreads, isEmpty);
    expect(bench.notice.text, contains('no answer'));
    await tester.pump(RowAgents.again);
    await _settle(tester);
    expect(host.callingThreads, hasLength(1));
  });

  testWidgets('a start tried again after the host refused it keeps its thread '
      'and its access', (tester) async {
    final bench = await _bench(tester, linked: true);
    bench.host.openError = 'busy';
    bench.press('r1');
    await _settle(tester);
    bench.host.openError = null;
    bench.notice.open!();
    await _settle(tester);
    final [first, second] = bench.host.callingThreads;
    expect(second, first);
    expect(bench.core.grants.single.thread, first);
  });

  testWidgets('the links of forgotten hosts end when the Workspace opens and '
      'when a host is forgotten', (tester) async {
    final bench = await _bench(tester, linked: true);
    int ended() => bench.core.called('unlink_forgotten_hosts').length;
    expect(ended(), 1);
    bench.session.failHost('build-box', 'offline');
    await tester.pumpAndSettle();
    expect(ended(), 1);
    await bench.session.removeHost('build-box');
    await tester.pumpAndSettle();
    expect(ended(), 2);
  });

  Future<FakeAgentHost> claimant(_Bench bench) async {
    final host = FakeAgentHost()
      ..environment = desk
      ..pairing = 'link of a claimant';
    host.answered = () =>
        host.access = bench.core.link(desk, over: host.pairing, liq: '/bin/liq')
        ? .ready
        : .refused;
    await bench.session.addHost('claimant', host);
    return host;
  }

  testWidgets('a start goes over the pairing that holds the host, and over a '
      'refused one it carries no access', (tester) async {
    final bench = await _bench(tester, linked: true);
    final other = await claimant(bench);
    bench.session.failHost('build-box', 'offline');
    await tester.pumpAndSettle();
    expect(bench.agents.accessOn(desk), BridgeHostAccess.refused);
    bench.press('r1');
    await _settle(tester);
    expect(other.startThreads, hasLength(1));
    expect(other.callingThreads, isEmpty);
    expect(other.calls.join(), isNot(contains('help workspace')));
    expect(bench.core.grants, isEmpty);

    final again = FakeAgentHost()
      ..environment = desk
      ..pairing = _pairing
      ..answered = (() => bench.core.link(desk, liq: '/bin/liq'));
    await bench.session.addHost('build-box', again);
    await tester.pumpAndSettle();
    expect(bench.agents.accessOn(desk), BridgeHostAccess.ready);
    bench.press('r2');
    await _settle(tester);
    expect(other.startThreads, hasLength(1));
    expect(bench.core.grants.single.thread, again.callingThreads.single);
  });

  testWidgets('a start on its way waits for the pairing it was sent over', (
    tester,
  ) async {
    final bench = await _bench(tester, linked: true);
    final other = await claimant(bench);
    bench.session.failHost('build-box', 'offline');
    final start = bench.table.send('r1', 'thread-9', over: _pairing);
    await bench.workspace.settled;
    await _settle(tester);
    expect(other.startThreads, isEmpty);
    expect(bench.of('r1')!.stage, RowStage.waiting);

    final again = FakeAgentHost()
      ..environment = desk
      ..pairing = _pairing
      ..threadList = [threadOf('thread-9', running: true)]
      ..answered = (() => bench.core.link(desk, liq: '/bin/liq'));
    again.session.turnList = [_turn(1, .running, start.id)];
    await bench.session.addHost('build-box', again);
    await _settle(tester);
    expect(bench.table.workerOf('r1')!.thread, 'thread-9');
    expect(bench.core.grants.single.thread, 'thread-9');
    expect(other.startThreads, isEmpty);
  });

  testWidgets('a refused host is asked again once the host before it is '
      'forgotten, and gets access once a person chooses it', (tester) async {
    final bench = await _bench(tester, linked: true);
    final other = await claimant(bench);
    await tester.pumpAndSettle();
    expect(other.access, BridgeHostAccess.refused);
    bench.core.forgets = () => bench.core.unlink(desk);
    await bench.session.removeHost('build-box');
    await tester.pumpAndSettle();
    expect(other.reads['answer'], 2);
    expect(bench.agents.accessOn(desk), BridgeHostAccess.ready);
    bench.press('r1');
    await _settle(tester);
    expect(other.startThreads, hasLength(1));
    expect([...other.callingThreads, ...bench.core.grants], isEmpty);

    await bench.workspace.choosePairing(bench.table.automation);
    bench.press('r2');
    await _settle(tester);
    expect(bench.core.grants.single.thread, other.callingThreads.single);
  });
}
