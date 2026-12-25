import 'package:liquid/src/rust/api/automation.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/rust/api/session.dart';
import 'package:liquid/src/rust/api/several_rows.dart';
import 'package:liquid/src/rust/api/templates.dart';
import 'package:liquid/src/rust/api/workspace.dart';

import 'package:liquid/src/workspace/cell_values.dart' show emptyValue;
import 'package:liquid/src/workspace/workspace_state.dart' show query;

import 'core_kit.dart';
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
  bool askAccess = false,
  String root = '/work/acme-api',
  bool together = false,
}) => BridgeAssign(
  host: host,
  hostName: hostName,
  agent: agent ? builder : null,
  thread: agent
      ? null
      : BridgeNewThread(
          root: root,
          project: root.isEmpty ? '' : 'acme-api',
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
          askAccess: askAccess,
          together: together,
        ),
  task: task,
);

const assigningFields = [
  BridgeField(id: 'name', name: 'Name', kind: .text, options: [], formula: ''),
  BridgeField(
    id: 'assign',
    name: 'Assign',
    kind: .button,
    options: [],
    formula: '',
  ),
];

BridgeWorker workerIn(String thread, {String host = desk}) => BridgeWorker(
  host: host,
  hostName: 'This Mac',
  thread: thread,
  assignment: 'start-$thread',
  shared: false,
  rows: 1,
);

class AssigningTable(final CoreWorkspace core, final String table) {
  final rows = <String, String>{};
  late String automation;

  BridgeApplied _change(BridgeMutation mutation) =>
      core.now((bridge) => bridge.apply(mutation: mutation));

  String _field(BridgeFieldKind kind) =>
      core.database(table).fields.firstWhere((field) => field.kind == kind).id;

  String get button => _field(.button);

  void automate(
    BridgeAssign? assign, {
    bool notify = false,
    List<BridgeFilter> onlyIf = const [],
  }) {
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
              BridgeStep(
                kind: .assign,
                cells: const [],
                assign: assign,
                onlyIf: onlyIf,
              ),
            if (notify)
              const BridgeStep(kind: .notify, cells: [], message: 'Assigned'),
          ],
        ),
      ),
    ).automation!;
    if (assign != null || notify) switchTo(on: true);
  }

  void cameAlong(BridgeAssign? assign) {
    final came = core
        .ask(.automations)
        .automations
        .singleWhere((known) => known.setup.trigger?.table == table);
    automation = came.id;
    if (assign == null) return;
    _change(
      mutation(
        .setAutomation,
        automation: automation,
        automationSetup: BridgeAutomationSetup(
          name: came.setup.name,
          trigger: came.setup.trigger,
          conditions: came.setup.conditions,
          steps: [
            for (final step in came.setup.steps)
              if (step.assign == null)
                step
              else
                BridgeStep(kind: .assign, cells: const [], assign: assign),
          ],
        ),
      ),
    );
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
    return starts.lastWhere((start) => start.row?.row == row);
  }

  List<BridgeStart> get starts => core.now((bridge) => bridge.starts());

  void pressTogether(Iterable<String> names) => core.now(
    (bridge) => bridge.pressRows(
      press: BridgeRowsPress(
        table: table,
        rows: [for (final name in names) rowOf(name)],
        field: _field(.button),
      ),
      shown: BridgeRowsShown(
        query: query(.rows, block: table),
        groups: const [],
      ),
      agents: const BridgeAgentsAnswer(askAbove: 1000, confirmed: 0),
    ),
  );

  List<BridgeStart> sendTogether(Iterable<String> names, String thread) {
    pressTogether(names);
    final ids = [for (final start in starts) start.id];
    core
      ..now(
        (bridge) => bridge.confirmStarts(confirmed: ids, declined: const []),
      )
      ..now((bridge) => bridge.startOrder(start: ids.first))
      ..now((bridge) => bridge.sendStarts(starts: ids, thread: thread));
    return starts;
  }

  List<BridgeStart> acceptTogether(Iterable<String> names, String thread) {
    final sent = sendTogether(names, thread);
    core.now((bridge) => bridge.acceptStart(start: sent.first.id));
    return sent;
  }

  void takeOut(String name) => _change(
    mutation(
      .setCell,
      block: table,
      row: rowOf(name),
      field: _field(.agent),
      cell: emptyValue,
    ),
  );

  BridgeStart confirm(String name) {
    final start = press(name);
    core.now(
      (bridge) =>
          bridge.confirmStarts(confirmed: [start.id], declined: const []),
    );
    return start;
  }

  BridgeStart send(String name, String thread, {String? over}) {
    final start = confirm(name);
    core
      ..now((bridge) => bridge.startOrder(start: start.id, over: over))
      ..now(
        (bridge) =>
            bridge.sendStarts(starts: [start.id], thread: thread, over: over),
      );
    return start;
  }

  void refuse(String name, String reason, {String? thread}) {
    final start = thread == null ? confirm(name) : send(name, thread);
    core.now((bridge) => bridge.refuseStart(start: start.id, reason: reason));
  }

  BridgeWorker accept(String name, String thread, {String? over}) {
    final start = send(name, thread, over: over);
    core.now((bridge) => bridge.acceptStart(start: start.id, over: over));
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

List<AssigningTable> pageFromTemplate(CoreKit kit, {BridgeAssign? assign}) {
  final template = kit
      .change(
        mutation(
          .duplicatePage,
          page: kit.page,
          on: true,
          copied: BridgeCopied(
            pages: false,
            parts: [
              for (final view in kit.views)
                BridgeCopiedPart(id: view.block, app: false, rows: false),
            ],
          ),
        ),
      )
      .page!;
  kit.page = kit
      .change(
        mutation(
          .createPageFrom,
          area: kit.core.areas.first.id,
          template: template,
        ),
      )
      .page!;
  return [
    for (final view in kit.views)
      AssigningTable(kit.core, view.block)..cameAlong(assign),
  ];
}
