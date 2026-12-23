import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/automation.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/rust/api/local_model.dart';
import 'package:liquid/src/workspace/local_model.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'core_kit.dart';

const category = BridgeField(
  id: 'category',
  name: 'Category',
  kind: .select,
  options: [
    BridgeOption(id: 'food', name: 'Food', color: 5),
    BridgeOption(id: 'home', name: 'Home', color: 6),
  ],
  formula: '',
);

BridgeAutomationSetup sorting(
  CoreKit kit, {
  List<BridgeStep>? steps,
  List<BridgeStep> more = const [],
  bool outside = false,
}) => BridgeAutomationSetup(
  name: 'Sort new rows',
  trigger: BridgeTrigger(kind: .rowAdded, table: kit.table),
  conditions: const [],
  steps:
      steps ??
      [
        fillStep(
          BridgeFill(
            read: [kit.id('name')],
            fill: [kit.id('category')],
            instruction: '',
            like: 10,
            unsure: .below60,
          ),
        ),
        ...more,
      ],
  outside: outside,
);

extension FillKit on CoreKit {
  String get table => core.tables.single.id;

  String automate(BridgeAutomationSetup setup, {bool on = true}) {
    final made = change(mutation(.createAutomation, automationSetup: setup));
    final id = made.automation!;
    final kept = core.ask(.automations).automations;
    if (kept.singleWhere((kept) => kept.id == id).on_ != on) {
      change(mutation(.setAutomationOn, automation: id, on: on));
    }
    return id;
  }

  Future<void> connected({
    List<BridgeRow> rows = const [],
    Map<String, String> device = const {},
  }) async {
    workspace = WorkspaceState(connect(device));
    addTearDown(workspace.dispose);
    page = (await workspace.start())!.page;
    await add([TablePart(rows)]);
  }

  int fillEmpty(String automation) =>
      core.now((bridge) => bridge.fillEmptyRows(automation: automation));

  List<BridgeWaiting> get asks => core.now((bridge) => bridge.asks());

  BridgeRow row(String name) =>
      core.rowsOf(table).singleWhere((row) => row.id == id(name));

  String? categoryOf(String name) => nameOf(
    row(name).cells
        .where((cell) => cell.field == id('category'))
        .firstOrNull
        ?.value
        .text,
  );

  int called(String name) => core.called(name).length;
}

BridgeWaiting asked(String row) => BridgeWaiting(
  id: 'ask $row',
  automation: 'a1',
  name: 'Sort new rows',
  table: 't',
  row: row,
  title: 'Ticket $row',
  confirmed: false,
);

BridgeAiMark markOf(
  BridgeMarkState state, {
  String? computer,
  bool here = false,
}) => BridgeAiMark(
  id: 'mark',
  field: 'category',
  at: 0,
  automation: 'a1',
  state: state,
  computer: computer,
  here: here,
  chances: const [
    BridgeChance(option: 'food', checked: false, percent: 71),
    BridgeChance(option: 'home', checked: false, percent: 29),
  ],
);

Map<String, Object?> modelAt(
  BridgeModelStage stage, {
  int loaded = 0,
  int? secondsLeft,
  int needs = 0,
  int has = 0,
  int? update,
}) => {
  'stage': stage.name,
  'loaded': loaded,
  'total': 3000000000,
  'seconds_left': secondsLeft,
  'needs': needs,
  'has': has,
  'update': update,
};
