import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/automation.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/rust/api/calculation.dart' show BridgeValueKind;
import 'package:liquid/src/workspace/table_cells.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'fake_workspace.dart';
import 'page_kit.dart';
import 'focus_kit.dart';

const buttonFields = [
  ...expenseFields,
  BridgeField(
    id: 'flag',
    name: 'Flag',
    kind: BridgeFieldKind.button,
    options: [],
    formula: '',
  ),
];

BridgeAutomationSetup flagLarge(
  String table, {
  String name = 'Flag large expenses',
  String field = 'amount',
  BridgeMatch matches = BridgeMatch.above,
  BridgeCell? value,
  List<BridgeStep> steps = const [
    BridgeStep(
      kind: BridgeStepKind.notify,
      cells: [],
      message: 'Large expense: {name}',
    ),
  ],
}) => BridgeAutomationSetup(
  name: name,
  trigger: BridgeTrigger(
    kind: BridgeTriggerKind.fieldChanged,
    table: table,
    field: field,
  ),
  conditions: [
    BridgeFilter(
      field: field,
      matches: matches,
      value: value ?? cell(BridgeCellKind.number, number: 500),
    ),
  ],
  steps: steps,
);

BridgeWorkspaceAutomation automationOf(
  String table,
  BridgeAutomationSetup setup,
) => BridgeWorkspaceAutomation(
  id: 'a1',
  setup: setup,
  on_: true,
  owner: table,
  role: canEdit,
);

Future<String> showBudget(
  WidgetTester tester,
  PageKit kit, {
  List<BridgeRow> rows = const [],
}) async {
  await kit.show(tester, [TablePart(rows, fields: buttonFields)]);
  return kit.fake.databases.keys.single;
}

Future<void> openAutomations(WidgetTester tester) =>
    tap(tester, find.byKey(const Key('sidebar automations')));

Future<void> choose(WidgetTester tester, String token, String choice) async {
  await tap(tester, find.byKey(Key('token $token')));
  await tap(tester, find.text(choice).last);
}

Future<void> turnOn(WidgetTester tester, PageKit kit) async {
  await kit.workspace.apply(
    mutation(BridgeMutationKind.setAutomationOn, automation: 'a1', on: true),
  );
  await tester.pumpAndSettle();
}

BridgeAutomationSetup lastSetup(PageKit kit) =>
    kit.applied(BridgeMutationKind.setAutomation).last.automationSetup!;

Future<void> rename(WidgetTester tester, String name) async {
  await tester.enterText(find.byKey(const Key('automation name')), name);
  await tester.testTextInput.receiveAction(TextInputAction.done);
  await tester.pumpAndSettle();
}

void main() {
  testWidgets('a new Automation is built as a sentence: when, if and '
      'then', (tester) async {
    final kit = PageKit(statusBar: true);
    final table = await showBudget(tester, kit);
    await openAutomations(tester);

    kit.fake.refuseKinds = {BridgeMutationKind.createAutomation};
    await tap(tester, find.text('New Automation'));
    expectOne(find.textContaining('Liquid did not save this change'));
    expectOne(find.text('New Automation'));

    kit.fake.refuseKinds = {};
    await tap(tester, find.text('New Automation'));
    expect(kit.applied(BridgeMutationKind.createAutomation), hasLength(1));

    await choose(tester, 'when', 'a field changes');
    await choose(tester, 'table', 'Expenses');
    await choose(tester, 'field', 'Amount');
    expect(
      lastSetup(kit).trigger,
      BridgeTrigger(
        kind: BridgeTriggerKind.fieldChanged,
        table: table,
        field: 'amount',
      ),
    );

    await choose(tester, 'add condition', 'Amount');
    await choose(tester, 'test 0', 'is more than');
    await tester.enterText(find.byKey(const Key('value 0')), '500');
    await tester.testTextInput.receiveAction(TextInputAction.done);
    await tester.pumpAndSettle();
    final condition = lastSetup(kit).conditions.single;
    expect(condition.matches, BridgeMatch.above);
    expect(condition.value?.number, 500);

    await choose(tester, 'condition field 0', 'Paid');
    final paid = lastSetup(kit).conditions.single;
    expect(
      (paid.field, paid.matches, paid.value?.checked),
      ('paid', BridgeMatch.is_, true),
    );
    expectOne(find.byKey(const Key('token test 0')));
    expectOne(find.text('is checked'));
    await choose(tester, 'condition field 0', 'Amount');
    await choose(tester, 'test 0', 'is more than');
    await tester.enterText(find.byKey(const Key('value 0')), '500');
    await tester.testTextInput.receiveAction(TextInputAction.done);
    await tester.pumpAndSettle();

    await choose(tester, 'add action', 'show a notification');
    await tester.enterText(
      find.byKey(const Key('message 0')),
      'Large expense: {Name}',
    );
    await tester.testTextInput.receiveAction(TextInputAction.done);
    await tester.pumpAndSettle();
    expect(lastSetup(kit).steps.single.message, 'Large expense: {name}');

    await choose(tester, 'add action', 'set a field');
    await choose(tester, 'set field 1', 'Category');
    await choose(tester, 'set value 1', 'Home');
    final set = lastSetup(kit).steps.last;
    expect(
      (set.kind, set.field, set.value?.text),
      (BridgeStepKind.set_, 'category', 'home'),
    );

    await tester.enterText(
      find.byKey(const Key('automation name')),
      'Flag large expenses',
    );
    await tester.testTextInput.receiveAction(TextInputAction.done);
    await tester.pumpAndSettle();
    expect(lastSetup(kit).name, 'Flag large expenses');
  });

  testWidgets(
    'a button cell runs its Automations and their notices and '
    'failures show as status-bar notices; Test and the switch reach the core',
    (tester) async {
      final kit = PageKit(statusBar: true);
      final table = await showBudget(tester, kit, rows: expenses);
      kit.fake.automations.add(automationOf(table, flagLarge(table)));
      await turnOn(tester, kit);

      kit.fake.ranNext = const [
        BridgeRan(
          automation: 'a1',
          name: 'Flag large expenses',
          notices: ['Large expense: Groceries'],
        ),
      ];
      await tester.tap(kit.inTable(find.byType(CellButton)).first);
      await tester.pump();
      expect(kit.fake.pressed.single, (table, 'r1', 'flag'));
      expectOne(find.text('Large expense: Groceries'));
      await tester.pump(const Duration(seconds: 6));
      await tester.pumpAndSettle();
      expectNone(find.text('Large expense: Groceries'));

      await openAutomations(tester);
      await tap(tester, find.text('Flag large expenses'));
      kit.fake.ranNext = const [
        BridgeRan(
          automation: 'a1',
          name: 'Flag large expenses',
          notices: [],
          failure: 'not found',
        ),
      ];
      await tester.tap(find.text('Test'));
      await tester.pump();
      expect(kit.fake.tested, ['a1']);
      expectOne(find.text('“Flag large expenses” did not run: not found'));

      await tap(tester, find.byKey(const Key('automation on')));
      expect(kit.applied(BridgeMutationKind.setAutomationOn).last.on_, isFalse);
      await tester.pump(const Duration(seconds: 6));
    },
  );

  testWidgets('an added row sets a cell to a value or to the triggering row'
      's field', (tester) async {
    final kit = PageKit(statusBar: true);
    await showBudget(tester, kit);
    await openAutomations(tester);
    await tap(tester, find.text('New Automation'));
    await choose(tester, 'when', 'a row is added');
    await choose(tester, 'table', 'Expenses');
    await choose(tester, 'add action', 'add a row');
    await choose(tester, 'row table 0', 'Expenses');
    await choose(tester, 'add cell 0', 'Name');
    await choose(tester, 'cell source 0 0', 'Name');
    final copied = lastSetup(kit).steps.single.cells.single;
    expect((copied.field, copied.from, copied.value), ('name', 'name', null));
    await choose(tester, 'cell source 0 0', 'a value');
    expect(lastSetup(kit).steps.single.cells.single.from, isNull);
  });

  testWidgets('a Create a Page step names a template, an area, a Page and '
      'the title field', (tester) async {
    final kit = PageKit(statusBar: true);
    await showBudget(tester, kit);
    await kit.workspace.duplicatePage(kit.page, template: true);
    await tester.pumpAndSettle();
    final area = kit.fake.areas.single.id;
    final template = kit.fake.pages[area]!
        .singleWhere((page) => page.template)
        .id;
    await openAutomations(tester);
    await tap(tester, find.text('New Automation'));
    await choose(tester, 'when', 'a field changes');
    await choose(tester, 'table', 'Expenses');
    await choose(tester, 'field', 'Amount');
    await choose(tester, 'add action', 'create a Page');
    final created = lastSetup(kit).steps.single;
    expect(
      (created.kind, created.template, created.area, created.field),
      (BridgeStepKind.createPage, template, area, null),
    );
    await choose(tester, 'page title 0', 'Name');
    expect(lastSetup(kit).steps.single.field, 'name');
  });

  testWidgets('a formula field is tested as the kind of its last value', (
    tester,
  ) async {
    final kit = PageKit(statusBar: true);
    await kit.show(tester, [
      TablePart(
        const [],
        fields: [
          ...buttonFields,
          const BridgeField(
            id: 'label',
            name: 'Label',
            kind: BridgeFieldKind.formula,
            options: [],
            formula: 'IF({amount} > 100, "big", "")',
          ),
        ],
      ),
    ]);
    kit.fake.formulaLast[kit.fake.databases.keys.single] = [
      const BridgeComputed(
        field: 'label',
        value: 'big',
        kind: BridgeValueKind.text,
        number: 0,
      ),
    ];
    await openAutomations(tester);
    await tap(tester, find.text('New Automation'));
    await choose(tester, 'when', 'a field changes');
    await choose(tester, 'table', 'Expenses');
    await choose(tester, 'field', 'Amount');
    await choose(tester, 'add condition', 'Label');
    await choose(tester, 'test 0', 'contains');
    await tester.enterText(find.byKey(const Key('value 0')), 'big');
    await tester.testTextInput.receiveAction(TextInputAction.done);
    await tester.pumpAndSettle();
    final condition = lastSetup(kit).conditions.single;
    expect(
      (condition.field, condition.matches, condition.value?.text),
      ('label', BridgeMatch.contains, 'big'),
    );
  });

  testWidgets('an option removed turns its Automation off and says which '
      'option went', (tester) async {
    final kit = PageKit(statusBar: true);
    final table = await showBudget(tester, kit);
    kit.fake.automations.add(
      BridgeWorkspaceAutomation(
        id: 'a1',
        setup: flagLarge(table),
        on_: false,
        role: canEdit,
        attention: const BridgeAttention(
          kind: BridgeAttentionKind.optionRemoved,
          table: 'Expenses',
          field: 'Category',
          option: 'Review',
        ),
      ),
    );
    await kit.workspace.apply(
      mutation(BridgeMutationKind.setAutomationOn, automation: 'a1', on: false),
    );
    await tester.pumpAndSettle();
    await openAutomations(tester);
    await tap(tester, find.text('Flag large expenses'));
    expectOne(
      find.textContaining(
        'Turned off: the option “Review” of “Category” in “Expenses” was removed',
      ),
    );
  });
}
