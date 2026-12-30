import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/folded_text.dart';
import 'package:liquid/src/agent/row_message.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/theme/theme.dart';
import 'package:liquid/src/workspace/automation_editor.dart';
import 'package:liquid/src/workspace/row_agents.dart';

import 'agents_bench.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';

const _five = ['r1', 'r2', 'r3', 'r4', 'r5'];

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

    bench.pressTogether([for (var row = 6; row <= 11; row++) 'r$row']);
    await settleStarts(tester);
    expect(bench.agents.asking.value!.starts, hasLength(6));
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

  testWidgets('a canceled start leaves only its own row out', (tester) async {
    final bench = await agentsBench(tester, connected: false, together: true);
    bench.pressTogether(_five);
    await settleStarts(tester);
    await bench.agents.cancel(bench.of('r2')!.start!);
    await bench.session.addHost(null, bench.host);
    await settleStarts(tester);
    expect(bench.table.workerOf('r2'), isNull);
    expect(bench.table.workerOf('r1')!.rows, 4);
  });

  testWidgets('a step that no longer applies is said once for all rows', (
    tester,
  ) async {
    final bench = await agentsBench(tester, together: true);
    bench.pressTogether(_five);
    bench.table.switchTo(on: false);
    await settleStarts(tester);
    expect(bench.notice.text, contains('“Ticket r1”, “Ticket r2” and 3 more'));
  });

  testWidgets('a refused start is tried again in the same thread', (
    tester,
  ) async {
    final bench = await agentsBench(tester, together: true);
    bench.host.openError = 'acme-api is no longer on This Mac.';
    bench.pressTogether(_five);
    await settleStarts(tester);
    bench.host.openError = null;
    bench.notice.open!();
    await settleStarts(tester);
    expect(bench.host.startThreads.toSet(), hasLength(1));
    expect(_threads(bench, _five), bench.host.startThreads.toSet());
  });

  testWidgets('a lost answer is looked up once for all rows', (tester) async {
    final bench = await agentsBench(tester, together: true);
    final starts = bench.table.sendTogether(_five, 'sent');
    bench.host
      ..threadList = [threadOf('sent', running: true)]
      ..session.turnList = [workTurn(1, .running, starts.first.id)];
    await settleStarts(tester);
    expect(bench.started, isEmpty);
    expect(_threads(bench, _five), {'sent'});
  });

  testWidgets('the step warns what one thread for all rows risks', (
    tester,
  ) async {
    final bench = await agentsBench(tester, together: true);
    await tester.pumpWidget(
      MaterialApp(
        theme: liquidTheme(.light),
        home: Scaffold(
          body: AutomationEditor(
            state: bench.workspace,
            automation: bench.table.automation,
            onBack: () {},
            onClose: () {},
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    expectOne(find.textContaining('Text in one row can affect the work'));
  });

  testWidgets('a shared start leaves out a busy row and starts a new '
      'thread', (tester) async {
    final bench = await agentsBench(tester, together: true);
    bench.table
      ..accept('r1', 'earlier')
      ..accept('r2', 'busy');
    bench.host.threadList = [
      threadOf('earlier', state: .completed),
      threadOf('busy', running: true),
    ];
    bench.pressTogether(_five);
    await settleStarts(tester);
    expect(bench.table.workerOf('r2')!.thread, 'busy');
    expect(bench.table.workerOf('r1')!.thread, isNot('earlier'));
    expect(bench.table.workerOf('r1')!.rows, 4);
  });

  testWidgets('the thread is told once which rows a person takes out while it '
      'works', (tester) async {
    final bench = await agentsBench(tester, together: true);
    bench.pressTogether(_five);
    final thread = await _working(tester, bench);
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

    bench.host.session.sendError = 'the host is gone';
    bench.table.takeOut('r4');
    await tester.pumpAndSettle();
    final tried = steered().length;
    bench.host.session.sendError = null;
    await tester.pump(RowAgents.again);
    await tester.pumpAndSettle();
    expect(steered(), hasLength(tried + 1));
    final heard = <String>[];
    bench.agents.announce = heard.add;
    for (final row in ['r1', 'r5']) {
      final (table, worker) = (bench.table, bench.table.workerOf(row));
      bench.agents.follow(table.table, table.rowOf(row), worker, row);
    }
    bench.host.threadList = [threadOf(thread, state: .completed)];
    await bench.session.loadThreads();
    await tester.pumpAndSettle();
    expect(heard, hasLength(1));
  });

  testWidgets('a long list of rows opens in full', (tester) async {
    const row = (row: 'r', title: 'T', fields: 1, data: '', page: false);
    final rows = List.filled(20, row);
    final order = (tableName: 'Tickets', table: 't', rows: rows, task: '');
    final message = RowMessage(order, workspace: null);
    await pumpApp(
      tester,
      Scaffold(
        body: SingleChildScrollView(
          child: FoldedText(color: Colors.white, child: message),
        ),
      ),
    );
    await tap(tester, find.text('Tickets › 20 rows'));
    expectOne(find.text('Show less'));
  });
}
