import 'package:liquid/src/rust/api/automation.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/rust/api/session.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'core_workspace.dart';

const desk = 'env-desk';

const builder = BridgeNamedAgent(id: 'agent-builder', name: 'Builder');

BridgeAssign assignOf({
  bool agent = false,
  String host = desk,
  String hostName = 'This Mac',
  BridgePermissions permissions = .supervised,
  String task = 'Fix it',
  String? role,
  String? area,
  String? effort,
}) => BridgeAssign(
  host: host,
  hostName: hostName,
  agent: agent ? builder : null,
  thread: agent
      ? null
      : BridgeNewThread(
          root: '/work/acme-api',
          project: 'acme-api',
          model: BridgeModelChoice(
            instance: 'claude',
            model: 'opus',
            optionIds: const [],
            values: [?effort],
            toggleIds: const [],
          ),
          permissions: permissions,
          role: role,
          area: area,
        ),
  task: task,
);

class AssigningTable(final CoreWorkspace core, final String table) {
  final rows = <String, String>{};
  late String automation;

  BridgeApplied _change(BridgeMutation mutation) =>
      core.now((bridge) => bridge.apply(mutation: mutation));

  String _field(BridgeFieldKind kind) =>
      core.database(table).fields.firstWhere((field) => field.kind == kind).id;

  void automate(BridgeAssign? assign, {bool notify = false}) {
    automation = _change(
      mutation(
        .createAutomation,
        automationSetup: BridgeAutomationSetup(
          name: 'Assign a ticket',
          trigger: BridgeTrigger(
            kind: .clicked,
            table: table,
            field: _field(.button),
          ),
          conditions: const [],
          steps: [
            if (assign != null)
              BridgeStep(kind: .assign, cells: const [], assign: assign),
            if (notify)
              const BridgeStep(kind: .notify, cells: [], message: 'Assigned'),
          ],
        ),
      ),
    ).automation!;
    if (assign != null || notify) switchTo(on: true);
  }

  void switchTo({required bool on}) =>
      _change(mutation(.setAutomationOn, automation: automation, on: on));

  String rowOf(String name) => rows[name] ??= core.person({
    'AddRow': {
      'block': table,
      'place': 'Last',
      'cells': [
        [
          core.database(table).fields.first.id,
          {'Text': 'Ticket $name'},
        ],
      ],
    },
  })!;

  BridgeStart press(String name) {
    final row = rowOf(name);
    core.now(
      (bridge) => bridge.press(table: table, row: row, field: _field(.button)),
    );
    return starts.lastWhere((start) => start.row == row);
  }

  List<BridgeStart> get starts => core.now((bridge) => bridge.starts());

  BridgeStart confirm(String name) {
    final start = press(name);
    core.now(
      (bridge) =>
          bridge.confirmStarts(confirmed: [start.id], declined: const []),
    );
    return start;
  }

  BridgeStart send(String name, String thread) {
    final start = confirm(name);
    core.now((bridge) => bridge.sendStart(start: start.id, thread: thread));
    return start;
  }

  void refuse(String name, String reason, {String? thread}) {
    final start = thread == null ? confirm(name) : send(name, thread);
    core.now((bridge) => bridge.refuseStart(start: start.id, reason: reason));
  }

  BridgeWorker accept(String name, String thread) {
    final start = send(name, thread);
    core.now((bridge) => bridge.acceptStart(start: start.id));
    return workerOf(name)!;
  }

  BridgeWorker? workerOf(String name) {
    for (final row in core.rowsOf(table)) {
      if (row.id != rows[name]) continue;
      for (final cell in row.cells) {
        if (cell.value.worker case final worker?) return worker;
      }
    }
    return null;
  }
}
