import 'package:liquid/src/rust/api/automation.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/rust/api/local_model.dart';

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

const fillCategory = BridgeFill(
  read: ['name'],
  fill: ['category'],
  instruction: '',
  like: 10,
  unsure: .below60,
);

BridgeWorkspaceAutomation filling(
  String table, {
  String id = 'a1',
  String name = 'Sort new rows',
  BridgeFill fill = fillCategory,
  bool on = true,
  bool outside = false,
  List<BridgeStep> more = const [],
}) => BridgeWorkspaceAutomation(
  missing: const [],
  id: id,
  setup: BridgeAutomationSetup(
    name: name,
    trigger: BridgeTrigger(kind: .rowAdded, table: table),
    conditions: const [],
    steps: [
      BridgeStep(kind: .fill, cells: const [], fill: fill),
      ...more,
    ],
    outside: outside,
  ),
  on_: on,
  owner: table,
  role: '00000000000000000000000000000002',
);

BridgeWaiting asked(
  String row, {
  String table = 't',
  String automation = 'a1',
  bool confirmed = false,
  String? failed,
}) => BridgeWaiting(
  id: 'ask $row',
  automation: automation,
  name: 'Sort new rows',
  table: table,
  row: row,
  title: 'Ticket $row',
  confirmed: confirmed,
  failed: failed,
);

BridgeAiMark markOf(
  BridgeMarkState state, {
  String field = 'category',
  int at = 0,
  String? computer,
  bool here = false,
  List<(String, int)> chances = const [('food', 71), ('home', 29)],
}) => BridgeAiMark(
  id: 'mark $field $at',
  field: field,
  at: at,
  automation: 'a1',
  state: state,
  computer: computer,
  here: here,
  chances: [
    for (final (option, percent) in chances)
      BridgeChance(option: option, checked: false, percent: percent),
  ],
);
