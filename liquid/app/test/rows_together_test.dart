import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/folded_text.dart';
import 'package:liquid/src/agent/row_message.dart';
import 'package:liquid/src/menu.dart' show touchTarget;
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/theme/theme.dart';
import 'package:liquid/src/workspace/agent_cell.dart';
import 'package:liquid/src/workspace/assign_dialogs.dart';
import 'package:liquid/src/workspace/automation_editor.dart';
import 'package:liquid/src/workspace/row_agents.dart';

import 'agents_bench.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';

const _five = ['r1', 'r2', 'r3', 'r4', 'r5'];

List<String> _names(int count) => [
  for (var row = 1; row <= count; row++) 'r$row',
];

Set<String?> _threads(AgentsBench bench, List<String> rows) => {
  for (final row in rows) bench.table.workerOf(row)?.thread,
};

Future<String> _working(WidgetTester tester, AgentsBench bench) async {
  final starts = bench.table.starts;
  await settleStarts(tester);
  final thread = bench.host.startThreads.last;
  bench.host
    ..threadList = [threadOf(thread, running: true)]
    ..session.turnList = [
      turnOf(
        1,
        prompt: [for (final start in starts) '\nAssignment: ${start.id}\n']
            .join(),
        status: .running,
      ),
    ];
  await bench.session.loadThreads();
  await tester.pumpAndSettle();
  return thread;
}

Future<void> _phone(WidgetTester tester, Widget shown) async {
  tester.view
    ..devicePixelRatio = 1
    ..physicalSize = const Size(360, 780);
  addTearDown(tester.view.reset);
  await tester.pumpWidget(
    MaterialApp(
      theme: liquidTheme(.light),
      home: Scaffold(body: shown),
    ),
  );
  await tester.pumpAndSettle();
}

void main() {
  testWidgets('the rows of one change go to one thread with one message', (
    tester,
  ) async {
    final bench = await agentsBench(tester, together: true);
    bench.pressTogether(_five);
    final starts = bench.table.starts;
    await settleStarts(tester);

    for (final start in starts) {
      expect(bench.started.single, contains('Assignment: ${start.id}'));
    }
    expect(bench.started.single, endsWith('title=Ticket r1 and 4 more'));
    expect(bench.startCalls, ['send r1 r2 r3 r4 r5', 'accept r1']);
    expect(_threads(bench, _five), {bench.host.startThreads.single});
    expect(bench.table.workerOf('r3')!.rows, 5);
    expect(bench.table.starts, isEmpty);
  });

  testWidgets('taking the run back frees all rows and offers to stop their '
      'thread once', (tester) async {
    final bench = await agentsBench(tester, together: true);
    bench.pressTogether(_five);
    await _working(tester, bench);
    final [run, ...] = bench.core.entries();
    await bench.workspace.revertChanges(run.actions);
    await tester.pumpAndSettle();
    expect(_threads(bench, _five), {null});
    expect(bench.notice.text, contains('Ticket r1 and 4 more'));
    expect(bench.notice.openLabel, 'Stop');
    bench.notice.open!();
    await tester.pumpAndSettle();
    expect(
      bench.host.session.calls.where((call) => call == 'stop'),
      hasLength(1),
    );
    expect(
      bench.host.session.calls.where((call) => call.startsWith('steer ')),
      isEmpty,
    );
  });

  testWidgets('more than five rows ask first, and more than twenty need more '
      'threads', (tester) async {
    final bench = await agentsBench(tester, together: true);
    bench.pressTogether(_names(25));
    await settleStarts(tester);
    expect(bench.started, isEmpty);
    expect(bench.agents.asking.value!.starts, hasLength(25));
    bench.agents.asking.value!.assign(25);
    await settleStarts(tester);
    expect(bench.started, hasLength(2));
    expect(_threads(bench, _names(25)), bench.host.startThreads.toSet());
  });

  testWidgets('a canceled start leaves only its own row out', (tester) async {
    final bench = await agentsBench(tester, connected: false, together: true);
    bench.pressTogether(_five);
    await settleStarts(tester);
    await bench.agents.cancel(bench.of('r2')!.start!);
    await bench.session.addHost(null, bench.host);
    await settleStarts(tester);
    expect(bench.started, hasLength(1));
    expect(bench.table.workerOf('r2'), isNull);
    expect(bench.table.workerOf('r1')!.rows, 4);
  });

  testWidgets('a row that is worked on already is left out and named', (
    tester,
  ) async {
    final bench = await agentsBench(tester, together: true);
    bench.table.accept('r2', 'busy');
    bench.host.threadList = [threadOf('busy', running: true)];
    bench.pressTogether(_five);
    await settleStarts(tester);
    expect(bench.notice.text, 'An agent is already working on “Ticket r2”.');
    expect(bench.table.workerOf('r2')!.thread, 'busy');
    expect(bench.table.workerOf('r1')!.rows, 4);
    expect(bench.started, hasLength(1));
  });

  testWidgets('no row starts anything once the step no longer applies, and '
      'that is said once', (tester) async {
    final bench = await agentsBench(tester, together: true);
    bench.pressTogether(_five);
    bench.table.switchTo(on: false);
    await settleStarts(tester);
    expect(bench.started, isEmpty);
    expect(bench.table.starts, isEmpty);
    expect(
      bench.notice.text,
      '“Assign a ticket” did not assign “Ticket r1”, “Ticket r2” and 3 more: '
      'the Automation was turned off.',
    );
  });

  testWidgets('a refused start is said once and tried again for all rows', (
    tester,
  ) async {
    final bench = await agentsBench(tester, together: true);
    bench.host.openError = 'acme-api is no longer on This Mac.';
    bench.pressTogether(_five);
    await settleStarts(tester);
    for (final row in _five) {
      expect(bench.of(row)!.stage, RowStage.refused);
    }
    bench.host.openError = null;
    bench.notice.open!();
    await settleStarts(tester);
    expect(bench.host.startThreads.toSet(), hasLength(1));
    expect(_threads(bench, _five), bench.host.startThreads.toSet());
  });

  testWidgets('a lost answer is looked up once for all rows', (tester) async {
    final bench = await agentsBench(tester, together: true);
    final starts = bench.table.sendTogether(_five, 'sent');
    bench.nameAll();
    bench.host
      ..threadList = [threadOf('sent', running: true)]
      ..session.turnList = [workTurn(1, .running, starts.first.id)];
    await settleStarts(tester);
    expect(bench.started, isEmpty);
    expect(bench.startCalls.last, 'accept r1');
    expect(_threads(bench, _five), {'sent'});
  });

  testWidgets('the thread is told once which rows a person takes out while it '
      'works', (tester) async {
    final bench = await agentsBench(tester, together: true);
    bench.pressTogether(_five);
    await _working(tester, bench);
    List<String> steered() => [
      for (final call in bench.host.session.calls)
        if (call.startsWith('steer ')) call,
    ];
    expect(steered(), isEmpty);
    bench.table.takeOut('r2');
    await tester.pumpAndSettle();
    final row = bench.table.rowOf('r2');
    expect(steered(), [
      'steer The person took out row $row; leave it as it is.',
    ]);
    bench.table.takeOut('r3');
    await tester.pumpAndSettle();
    expect(steered(), hasLength(2));
    expect(steered().last, contains(bench.table.rowOf('r3')));
  });

  testWidgets('a thread that could not be told is told later, and holds up no '
      'other', (tester) async {
    final bench = await agentsBench(tester, together: true);
    final heard = <String>[];
    bench.workspace.notify = (level, text, {undo, open, openLabel}) =>
        heard.add(text);
    bench.pressTogether(_five);
    final lost = await _working(tester, bench);
    final rows = ['r6', 'r7', 'r8'];
    bench.pressTogether(rows);
    await settleStarts(tester);
    final other = bench.host.startThreads.last;
    final reached = bench.host.sessions[other] ??= FakeSession(id: other);
    final broken = bench.host.sessions[lost] ??= FakeSession(id: lost);
    for (final session in [reached, broken]) {
      session.turnList = [turnOf(1, prompt: '', status: .running)];
    }
    broken.sendError = 'the host is gone';
    bench.host.threadList = [
      threadOf(lost, running: true),
      threadOf(other, running: true),
    ];
    await bench.session.loadThreads();
    await tester.pumpAndSettle();
    int steered(FakeSession session) =>
        session.calls.where((call) => call.startsWith('steer ')).length;
    bench.table
      ..takeOut('r2')
      ..takeOut('r7');
    await tester.pumpAndSettle();
    expect(steered(reached), 1);
    await tester.pump(RowAgents.again);
    await tester.pumpAndSettle();
    final tried = steered(broken);
    expect(tried, greaterThan(1));
    expect(heard.where((said) => said.contains('taken out')), hasLength(1));
    broken.sendError = null;
    await tester.pump(RowAgents.again);
    await tester.pumpAndSettle();
    expect(steered(broken), tried + 1);
    await tester.pump(RowAgents.again);
    await tester.pumpAndSettle();
    expect((steered(broken), steered(reached)), (tried + 1, 1));
  });

  testWidgets('the end of a shared thread is announced once', (tester) async {
    final bench = await agentsBench(tester, together: true);
    final heard = <String>[];
    bench.agents.announce = heard.add;
    bench.pressTogether(_five);
    final thread = await _working(tester, bench);
    for (final row in _five) {
      bench.agents.follow(
        bench.table.table,
        bench.table.rowOf(row),
        bench.table.workerOf(row),
        'Ticket $row',
      );
    }
    bench.host.threadList = [threadOf(thread, state: .completed)];
    await bench.session.loadThreads();
    await tester.pumpAndSettle();
    expect(heard, ['“Ticket r1 and 4 more”: Completed']);
  });

  testWidgets('a row that worked in a shared thread starts a new one', (
    tester,
  ) async {
    final bench = await agentsBench(tester, together: true);
    bench.table.acceptTogether(_five, 'earlier');
    bench.host.threadList = [threadOf('earlier', state: .completed)];
    bench.pressTogether(['r1', 'r2']);
    await settleStarts(tester);
    expect(bench.host.startThreads.single, isNot('earlier'));
    expect(_threads(bench, ['r1', 'r2']), {bench.host.startThreads.single});
    expect(_threads(bench, ['r3', 'r4', 'r5']), {'earlier'});
    expect(bench.table.workerOf('r3')!.rows, 3);
  });

  testWidgets('at 360 px the step offers one thread for all rows and says '
      'what that risks', (tester) async {
    final bench = await agentsBench(tester);
    await _phone(
      tester,
      AutomationEditor(
        state: bench.workspace,
        automation: bench.table.automation,
        onBack: () {},
        onClose: () {},
      ),
    );
    await tap(tester, find.byKey(const Key('token assign rows 0')));
    final choice = find.text('all rows together');
    final other = find.text('each row').last;
    expect(
      tester.getTopLeft(choice).dy - tester.getTopLeft(other).dy,
      greaterThanOrEqualTo(touchTarget),
    );
    await tap(tester, choice);
    final risk = find.textContaining('Text in one row can affect the work');
    expectOne(risk);
    expect(tester.getBottomRight(risk).dx, lessThanOrEqualTo(360));
  });

  testWidgets('at 360 px a long list of rows opens in full, and each row is '
      'big enough to touch', (tester) async {
    final bench = await agentsBench(tester, together: true);
    final sent = bench.table.sendTogether(_names(20), 'thread');
    final order = bench.core.now(
      (bridge) => bridge.startOrder(start: sent.first.id),
    )!;
    await _phone(
      tester,
      SingleChildScrollView(
        child: FoldedText(
          color: Colors.white,
          child: RowMessage(
            rowOrderIn(order.message)!,
            workspace: bench.workspace,
          ),
        ),
      ),
    );
    await tap(tester, find.text('Tickets › 20 rows'));
    expectOne(find.text('Show less'));
    final last = find.ancestor(
      of: find.text('Ticket r20'),
      matching: find.byType(InkWell),
    );
    expect(tester.getSize(last.first).height, touchTarget);
  });

  testWidgets('at 360 px the question names the threads, and a row says how '
      'many share its thread', (tester) async {
    final bench = await agentsBench(tester, together: true);
    bench.pressTogether(_names(25));
    final many = ManyRows(bench.table.starts, (_) {});
    await _phone(
      tester,
      Builder(
        builder: (context) => TextButton(
          onPressed: () => askManyRows(context, many, 'Tickets'),
          child: const Text('ask'),
        ),
      ),
    );
    await tap(tester, find.text('ask'));
    expectOne(find.textContaining('to 2 new threads'));
    expectOne(find.text('Assign all 25'));
    await tap(tester, find.text('Cancel'));

    await settleStarts(tester);
    bench.agents.asking.value!.assign(5);
    await _working(tester, bench);
    await _phone(
      tester,
      AgentCell(
        state: bench.workspace,
        table: bench.table.table,
        row: bench.table.rowOf('r1'),
        title: 'Ticket r1',
        worker: bench.table.workerOf('r1'),
        fields: const [],
      ),
    );
    expectOne(find.textContaining('5 rows'));
  });
}
