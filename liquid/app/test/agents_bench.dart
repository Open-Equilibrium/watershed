import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/automation.dart';
import 'package:liquid/src/rust/api/thread.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/rust/third_party/meta_harness_core.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/workspace/row_agents.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'core_workspace.dart';
import 'fake_backend.dart';
import 'row_agents_kit.dart';

const _steps = {
  'send_starts': 'send',
  'unsend_start': 'unsend',
  'accept_start': 'accept',
  'refuse_start': 'refuse',
  'retry_start': 'retry',
  'cancel_start': 'cancel',
  'drop_start': 'drop',
};

const benchPairing = 'link of $desk';

class AgentsBench(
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

  void pressTogether(List<String> rows) {
    table.pressTogether(rows);
    nameAll();
  }

  void nameAll() {
    final names = {
      for (final MapEntry(key: name, value: row) in table.rows.entries)
        row: name,
    };
    for (final start in table.starts) {
      _rows[start.id] = names[start.row!.row]!;
    }
  }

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
        [
          step,
          for (final start in args['starts'] as List? ?? [args['start']])
            _rows[start],
          ?args['reason'],
        ].join(' ')
      else if (name == 'confirm_starts')
        for (final start in args['declined'] as List) 'drop ${_rows[start]}',
  ];
}

Future<AgentsBench> agentsBench(
  WidgetTester tester, {
  bool connected = true,
  bool agent = false,
  bool linked = false,
  bool together = false,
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
        together: together,
        hostName: linked ? 'Build server' : 'This Mac',
        role: linked ? canView : null,
        area: linked ? area : null,
      ),
    );
  if (linked) {
    at
      ..pairing = benchPairing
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
  return AgentsBench(at, core, table, session, workspace, agents);
}

Future<void> settleStarts(WidgetTester tester) async {
  await tester.pump(RowAgents.burst);
  await tester.pumpAndSettle();
}

BridgeTurn workTurn(int number, TurnStatus status, String assignment) =>
    turnOf(
      number,
      prompt: 'Row\nAssignment: $assignment\n\nTask',
      status: status,
    );
