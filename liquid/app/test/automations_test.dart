import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/menu.dart';
import 'package:liquid/src/rust/api/automation.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/workspace/automation_tokens.dart';
import 'package:liquid/src/workspace/table_cells.dart';
import 'package:liquid/src/workspace/workspace_state.dart';
import 'package:liquid/src/workspace/workspace_templates.dart';

import 'fake_workspace.dart';
import 'page_kit.dart';
import 'focus_kit.dart';

const buttonFields = [
  ...expenseFields,
  BridgeField(
    id: 'flag',
    name: 'Flag',
    kind: .button,
    options: [],
    formula: '',
  ),
];

BridgeAutomationSetup flagLarge(
  String table, {
  String name = 'Flag large expenses',
  String field = 'amount',
  BridgeMatch matches = .above,
  BridgeCell? value,
  List<BridgeStep> steps = const [
    BridgeStep(kind: .notify, cells: [], message: 'Large expense: {name}'),
  ],
}) => BridgeAutomationSetup(
  name: name,
  trigger: BridgeTrigger(kind: .fieldChanged, table: table, field: field),
  conditions: [
    BridgeFilter(
      field: field,
      matches: matches,
      value: value ?? cell(.number, number: 500),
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
  missing: const [],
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
    mutation(.setAutomationOn, automation: 'a1', on: true),
  );
  await tester.pumpAndSettle();
}

BridgeAutomationSetup lastSetup(PageKit kit) =>
    kit.applied(.setAutomation).last.automationSetup!;

Future<void> rename(WidgetTester tester, String name) async {
  await tester.enterText(find.byKey(const Key('automation name')), name);
  await tester.testTextInput.receiveAction(.done);
  await tester.pumpAndSettle();
}

String _cell(BridgeCell? cell) => switch (cell) {
  null => 'none',
  BridgeCell(kind: .number, :final number) => '$number',
  BridgeCell(kind: .checkbox, :final checked) => '$checked',
  BridgeCell(:final kind, :final text) => text ?? kind.name,
};

List<String> _described(BridgeAutomationSetup setup, FakeWorkspace fake) => [
  [
    'when',
    setup.trigger?.kind.name,
    ?setup.trigger?.field,
    ?fake.databases[setup.trigger?.table]?.name,
  ].join(' '),
  for (final test in setup.conditions)
    '${test.field} ${test.matches.name} ${_cell(test.value)}',
  for (final step in setup.steps)
    [
      step.kind.name,
      ?fake.databases[step.table]?.name,
      ?step.field,
      if (step.value != null) _cell(step.value),
      for (final cell in step.cells)
        if (!cell.fromRow)
          '${cell.field}=${cell.from == null ? _cell(cell.value) : '<${cell.from}'}',
      ?step.message,
      for (final area in fake.areas)
        if (area.id == step.area) 'in ${area.name}',
      if (step.parent != null) 'under a Page',
    ].join(' '),
];

String _token(Token token) => [
  '${token.name}: ',
  token.label,
  if (token.reference) '*',
  if (token.danger) '!',
  if (token.add) '+',
  ' [',
  [for (final (label, chosen, _) in token.choices) chosen ? '<$label>' : label]
      .join(', '),
  ']',
].join();

void main() {
  testWidgets('a new Automation is built as a sentence: when, if and '
      'then', (tester) async {
    final kit = PageKit(statusBar: true);
    final table = await showBudget(tester, kit);
    await openAutomations(tester);

    kit.fake.refuseKinds = {.createAutomation};
    await tap(tester, find.text('New Automation'));
    expectOne(find.textContaining('Liquid did not save this change'));
    expectOne(find.text('New Automation'));

    kit.fake.refuseKinds = {};
    await tap(tester, find.text('New Automation'));
    expect(kit.applied(.createAutomation), hasLength(1));

    await choose(tester, 'when', 'a field changes');
    await choose(tester, 'table', 'Expenses');
    await choose(tester, 'field', 'Amount');
    expect(
      lastSetup(kit).trigger,
      BridgeTrigger(kind: .fieldChanged, table: table, field: 'amount'),
    );

    await choose(tester, 'add condition', 'Amount');
    await choose(tester, 'test 0', 'is more than');
    await tester.enterText(find.byKey(const Key('value 0')), '500');
    await tester.testTextInput.receiveAction(.done);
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
    await tester.testTextInput.receiveAction(.done);
    await tester.pumpAndSettle();

    await choose(tester, 'add action', 'show a notification');
    await tester.enterText(
      find.byKey(const Key('message 0')),
      'Large expense: {Name}',
    );
    await tester.testTextInput.receiveAction(.done);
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
    await tester.testTextInput.receiveAction(.done);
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
      expect(kit.applied(.setAutomationOn).last.on_, isFalse);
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

  testWidgets('an added row links to the row that started it, while its field '
      'points at that Table', (tester) async {
    final kit = PageKit(statusBar: true);
    final expenses = await showBudget(tester, kit);
    final receipts = (await kit.workspace.apply(
      mutation(.addDatabaseBlock, page: kit.page, text: 'Receipts'),
    )).block!;
    BridgeField link(String id, String name, String? table) => BridgeField(
      id: id,
      name: name,
      kind: .link,
      options: const [],
      formula: '',
      link: table,
    );
    kit.fake.databases[receipts] = BridgeDatabase(
      name: 'Receipts',
      fields: [
        link('expense', 'Expense', expenses),
        link('part', 'Part of', receipts),
        link('loose', 'Loose', null),
      ],
    );
    await tester.pumpAndSettle();
    await openAutomations(tester);
    await tap(tester, find.text('New Automation'));
    await choose(tester, 'when', 'a row is added');
    await choose(tester, 'table', 'Expenses');
    await choose(tester, 'add action', 'add a row');
    await choose(tester, 'row table 0', 'Receipts');
    String token(String name) => _token(
      tester
          .widgetList<Token>(find.byType(Token))
          .singleWhere((token) => token.name == name),
    );
    expect(token('add cell 0'), 'add cell 0: cell+ [Expense]');
    await choose(tester, 'add cell 0', 'Expense');
    final cell = lastSetup(kit).steps.single.cells.single;
    expect(
      (cell.field, cell.fromRow, cell.from, cell.value),
      ('expense', true, null, null),
    );
    expect(token('cell source 0 0'), 'cell source 0 0: this row* [<this row>]');
    expectNone(find.byKey(const Key('token cell value 0 0')));

    await tap(tester, find.byKey(const Key('token table')));
    await tap(tester, inside(find.byType(Menu), find.text('Receipts')));
    expect(lastSetup(kit).steps.single.cells, isEmpty);
    expect(token('add cell 0'), 'add cell 0: cell+ [Part of]');
  });

  testWidgets('a Create a Page step fills the row’s own Page, or names an '
      'area, a Page and the title field', (tester) async {
    final kit = PageKit(statusBar: true);
    await showBudget(tester, kit);
    await kit.workspace.templates.save(kit.page, nothingCopied);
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
      (created.kind, created.template, created.area, created.row),
      (BridgeStepKind.createPage, template, area, true),
    );
    expectNone(find.byKey(const Key('token page title 0')));
    await choose(tester, 'only if 0', 'Amount');
    expect(lastSetup(kit).steps.single.row, isTrue);
    await choose(tester, 'page area 0', 'A separate Page in Private');
    expect(lastSetup(kit).steps.single.row, isFalse);
    expect(lastSetup(kit).steps.single.onlyIf, hasLength(1));
    await choose(tester, 'page title 0', 'Name');
    expect(lastSetup(kit).steps.single.field, 'name');
  });

  testWidgets('a field of several values is tested for any of them, and a step '
      'adds one and removes another', (tester) async {
    final kit = PageKit(statusBar: true);
    await kit.show(tester, [
      TablePart(
        const [],
        fields: [
          for (final field in expenseFields)
            changedField(field, several: field.id == 'category'),
        ],
      ),
    ]);
    await openAutomations(tester);
    await tap(tester, find.text('New Automation'));
    await choose(tester, 'when', 'a field changes');
    await choose(tester, 'table', 'Expenses');
    await choose(tester, 'field', 'Category');
    await choose(tester, 'add condition', 'Category');
    await choose(tester, 'test 0', 'contains any of');
    await choose(tester, 'value 0', 'Home');
    final condition = lastSetup(kit).conditions.single;
    expect(condition.matches, BridgeMatch.anyOf);
    expect(condition.value?.options, ['food', 'home']);

    await choose(tester, 'add action', 'add or remove values');
    await choose(tester, 'remove values 0', 'Home');
    var step = lastSetup(kit).steps.single;
    expect((step.kind, step.field), (BridgeStepKind.change, 'category'));
    expect(step.value?.options, ['food']);
    expect(step.remove?.options, ['home']);
    await choose(tester, 'only if 0', 'Category');
    await choose(tester, 'test 0 0', 'contains none of');
    await choose(tester, 'value 0 0', 'Home');
    step = lastSetup(kit).steps.single;
    expect(step.onlyIf.single.matches, BridgeMatch.noneOf);
    expect(step.onlyIf.single.value?.options, ['food', 'home']);
    expect(lastSetup(kit).conditions.single, condition);
    expect(step.remove?.options, ['home']);
    await tap(tester, find.byKey(const Key('token add values 0')));
    await tap(tester, inside(find.byType(Menu), find.text('Home')));
    step = lastSetup(kit).steps.single;
    expect(step.value?.options, ['food', 'home']);
    expect(step.remove?.options, isEmpty);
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
            kind: .formula,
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
        kind: .text,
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
    await tester.testTextInput.receiveAction(.done);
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
        missing: const [],
        attention: const BridgeAttention(
          kind: .optionRemoved,
          table: 'Expenses',
          field: 'Category',
          option: 'Review',
        ),
      ),
    );
    await kit.workspace.apply(
      mutation(.setAutomationOn, automation: 'a1', on: false),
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

  Future<PageKit> showSentence(WidgetTester tester) async {
    final kit = PageKit(statusBar: true);
    final table = await showBudget(tester, kit);
    await kit.workspace.templates.save(kit.page, nothingCopied);
    await tester.pumpAndSettle();
    final area = kit.fake.areas.single.id;
    final template = kit.fake.pages[area]!
        .singleWhere((page) => page.template)
        .id;
    BridgeFilter test(String field, BridgeMatch matches, [BridgeCell? value]) =>
        BridgeFilter(field: field, matches: matches, value: value);
    kit.fake.automations.add(
      automationOf(
        table,
        BridgeAutomationSetup(
          name: 'All of it',
          trigger: BridgeTrigger(
            kind: .fieldChanged,
            table: table,
            field: 'amount',
          ),
          conditions: [
            test('name', .contains, cell(.text, text: 'rent')),
            test('amount', .above, cell(.number, number: 500)),
            test('date', .below, cell(.date, text: '2026-11-01')),
            test('category', .is_, cell(.select, text: 'food')),
            test('paid', .is_, cell(.checkbox, checked: false)),
            test('gone', .notEmpty),
          ],
          steps: [
            BridgeStep(
              kind: .set_,
              field: 'category',
              value: cell(.select, text: 'home'),
              cells: const [],
            ),
            BridgeStep(
              kind: .addRow,
              table: table,
              cells: [
                BridgeStepCell(
                  field: 'name',
                  value: cell(.text, text: 'Copy'),
                ),
                const BridgeStepCell(field: 'amount', from: 'amount'),
                const BridgeStepCell(field: 'date', from: 'gone'),
                const BridgeStepCell(field: 'gone', fromRow: true),
              ],
            ),
            BridgeStep(
              kind: .createPage,
              template: template,
              area: area,
              parent: kit.page,
              field: 'name',
              cells: const [],
            ),
            const BridgeStep(kind: .notify, cells: [], message: 'Paid {name}'),
          ],
        ),
      ),
    );
    await turnOn(tester, kit);
    await openAutomations(tester);
    await tap(tester, find.text('All of it'));
    return kit;
  }

  testWidgets('the sentence names each part, its state and its choices', (
    tester,
  ) async {
    await showSentence(tester);
    expect(
      [
        for (final token in tester.widgetList<Token>(
          find.byType(Token, skipOffstage: false),
        ))
          _token(token),
      ],
      [
        'when: the field [a row is added, <a field changes>, a button is '
            'clicked]',
        'field: Amount* [Name, Date, Category, <Amount>, Paid]',
        'table: Expenses* [<Expenses>]',
        'condition field 0: Name* [<Name>, Date, Category, Amount, Paid]',
        'test 0: contains [is, is not, <contains>, is empty, is not empty]',
        'condition field 1: Amount* [Name, Date, Category, <Amount>, Paid]',
        'test 1: is more than [is, is not, <is more than>, is less than, is '
            'empty, is not empty]',
        'condition field 2: Date* [Name, <Date>, Category, Amount, Paid]',
        'test 2: is before [is, <is before>, is after, is empty, is not empty]',
        'condition field 3: Category* [Name, Date, <Category>, Amount, Paid]',
        'test 3: is [<is>, is not, is empty, is not empty]',
        'value 3: Food [<Food>, Home]',
        'condition field 4: Paid* [Name, Date, Category, Amount, <Paid>]',
        'test 4: is not checked [is checked, <is not checked>]',
        'condition field 5: a removed field*! [Name, Date, Category, Amount, '
            'Paid]',
        'test 5: is not empty [is empty, <is not empty>]',
        'add condition: and+ [Name, Date, Category, Amount, Paid]',
        'set field 0: Category* [Name, Date, <Category>, Amount, Paid]',
        'set value 0: Home [empty, Food, <Home>]',
        'only if 0: only if+ [Name, Date, Category, Amount, Paid]',
        'row table 1: Expenses* [<Expenses>]',
        'only if 1: only if+ [Name, Date, Category, Amount, Paid]',
        'cell field 1 0: Name* [<Name>, Date, Amount, Paid]',
        'cell source 1 0: a value [<a value>, Name]',
        'cell field 1 1: Amount* [Name, Date, <Amount>, Paid]',
        'cell source 1 1: Amount* [a value, <Amount>]',
        'cell field 1 2: Date* [Name, <Date>, Amount, Paid]',
        'cell source 1 2: a removed field*! [a value, Date]',
        'cell field 1 3: a removed field*! [Name, Date, Amount, Paid]',
        'cell source 1 3: this row*! []',
        'add cell 1: cell+ [Name, Date, Amount, Paid]',
        'page template 2: * [<Untitled>]',
        'page area 2: Private* [This row, <A separate Page in Private>]',
        'page parent 2: * [no Page, <Untitled>]',
        "page title 2: Name* [the template's title, <Name>]",
        'only if 2: only if+ [Name, Date, Category, Amount, Paid]',
        'only if 3: only if+ [Name, Date, Category, Amount, Paid]',
        'add action: action+ [set a field, add a row, assign to an agent, '
            'create a Page, show a notification]',
        'runs as: Can edit [Can manage, <Can edit>, Can comment, Can view]',
      ],
    );
  });

  testWidgets('each choice of the sentence changes that part only', (
    tester,
  ) async {
    final kit = await showSentence(tester);
    await kit.workspace.createArea('Archive');
    await kit.workspace.apply(
      mutation(.addDatabaseBlock, page: kit.page, text: 'Trips'),
    );
    await tester.pumpAndSettle();
    final written = <String>[];
    var before = _described(kit.fake.automations.single.setup, kit.fake);
    Future<void> change(String what, Finder found, [String? choice]) async {
      await tester.ensureVisible(found);
      await tap(tester, found);
      if (choice != null) {
        await tap(tester, inside(find.byType(Menu), find.text(choice)));
      }
      final after = _described(lastSetup(kit), kit.fake);
      final left = [
        for (final line in before)
          if (!after.contains(line)) line,
      ];
      final came = [
        for (final line in after)
          if (!before.contains(line)) line,
      ];
      written.add('$what: ${left.join('; ')} → ${came.join('; ')}');
      before = after;
    }

    for (final (token, choice) in [
      ('condition field 0', 'Amount'),
      ('test 0', 'is empty'),
      ('test 0', 'is less than'),
      ('test 1', 'is not'),
      ('value 3', 'Home'),
      ('test 4', 'is checked'),
      ('add condition', 'Category'),
      ('set value 0', 'empty'),
      ('set field 0', 'Paid'),
      ('set value 0', 'checked'),
      ('cell source 1 1', 'a value'),
      ('cell source 1 0', 'Name'),
      ('cell field 1 0', 'Amount'),
      ('add cell 1', 'Paid'),
      ('page parent 2', 'no Page'),
      ('page title 2', "the template's title"),
      ('page title 2', 'Name'),
      ('page area 2', 'A separate Page in Archive'),
    ]) {
      await change('$token, $choice', find.byKey(Key('token $token')), choice);
    }
    for (final line in ['condition 0', 'step 0']) {
      await change('remove $line', find.byKey(Key('remove $line')));
    }
    await change('table', find.byKey(const Key('token table')), 'Trips');
    await change('when', find.byKey(const Key('token when')), 'a row is added');
    await change(
      'row table',
      find.byKey(const Key('token row table 0')),
      'Trips',
    );
    expect(written, [
      'condition field 0, Amount: name contains rent → amount notEmpty none',
      'test 0, is empty: amount notEmpty none → amount empty none',
      'test 0, is less than: amount empty none → amount below 0.0',
      'test 1, is not: amount above 500.0 → amount isNot 500.0',
      'value 3, Home: category is_ food → category is_ home',
      'test 4, is checked: paid is_ false → paid is_ true',
      'add condition, Category:  → category notEmpty none',
      'set value 0, empty: set_ category home → set_ category empty',
      'set field 0, Paid: set_ category empty → set_ paid empty',
      'set value 0, checked: set_ paid empty → set_ paid true',
      'cell source 1 1, a value: addRow Expenses name=Copy amount=<amount '
          'date=<gone → addRow Expenses name=Copy amount=0.0 date=<gone',
      'cell source 1 0, Name: addRow Expenses name=Copy amount=0.0 '
          'date=<gone → addRow Expenses name=<name amount=0.0 date=<gone',
      'cell field 1 0, Amount: addRow Expenses name=<name amount=0.0 '
          'date=<gone → addRow Expenses amount=0.0 amount=0.0 date=<gone',
      'add cell 1, Paid: addRow Expenses amount=0.0 amount=0.0 date=<gone '
          '→ addRow Expenses amount=0.0 amount=0.0 date=<gone paid=',
      'page parent 2, no Page: createPage name in Private under a Page → '
          'createPage name in Private',
      "page title 2, the template's title: createPage name in Private → "
          'createPage in Private',
      'page title 2, Name: createPage in Private → createPage name in Private',
      'page area 2, A separate Page in Archive: createPage name in Private → '
          'createPage name in Archive',
      'remove condition 0: amount below 0.0 → ',
      'remove step 0: set_ paid true → ',
      'table:  → ',
      'when: when fieldChanged amount Expenses; amount isNot 500.0; date '
          'below 2026-11-01; category is_ home; paid is_ true; gone notEmpty '
          'none; category notEmpty none; addRow Expenses amount=0.0 amount=0.0 '
          'date=<gone paid=; createPage name in Archive; notify Paid {name} → '
          'when rowAdded Trips; addRow Expenses amount=0.0 amount=0.0 paid=; '
          'createPage in Archive; notify Paid {Name}',
      'row table: addRow Expenses amount=0.0 amount=0.0 paid= → addRow Trips',
    ]);
  });

  testWidgets('each step carries its own condition, which stays when the step '
      'changes and goes when the Table does', (tester) async {
    final kit = await showSentence(tester);
    await kit.workspace.apply(
      mutation(.addDatabaseBlock, page: kit.page, text: 'Trips'),
    );
    await tester.pumpAndSettle();
    Future<void> pick(String token, String choice) async {
      await tester.ensureVisible(find.byKey(Key('token $token')));
      await tap(tester, find.byKey(Key('token $token')));
      await tap(tester, inside(find.byType(Menu), find.text(choice)));
    }

    List<String> onlyIf(int step) => [
      for (final kept in lastSetup(kit).steps[step].onlyIf)
        '${kept.field} ${kept.matches.name} ${kept.value?.number}',
    ];
    final top = kit.fake.automations.single.setup.conditions.length;

    await pick('only if 0', 'Amount');
    await pick('test 0 0', 'is more than');
    await tester.enterText(find.byKey(const Key('value 0 0')), '500');
    await tester.testTextInput.receiveAction(.done);
    await tester.pumpAndSettle();
    expect(onlyIf(0), ['amount above 500.0']);
    expectOne(find.byKey(const Key('token condition field 0 0')));

    await pick('set value 0', 'Food');
    expect(lastSetup(kit).steps.first.value?.text, 'food');
    await pick('set field 0', 'Paid');
    expect(onlyIf(0), ['amount above 500.0']);

    await pick('only if 0', 'Name');
    expect(onlyIf(0), ['amount above 500.0', 'name notEmpty null']);
    await tester.ensureVisible(find.byKey(const Key('remove condition 0 0')));
    await tap(tester, find.byKey(const Key('remove condition 0 0')));
    expect(onlyIf(0), ['name notEmpty null']);

    await pick('only if 1', 'Amount');
    await pick('add cell 1', 'Paid');
    expect(onlyIf(1), ['amount notEmpty null']);
    expect(lastSetup(kit).conditions, hasLength(top));

    await tester.ensureVisible(find.byKey(const Key('token table')));
    await tap(tester, find.byKey(const Key('token table')));
    await tap(tester, inside(find.byType(Menu), find.text('Trips')));
    await pick('when', 'a row is added');
    expect(
      [for (final step in lastSetup(kit).steps) step.onlyIf.length],
      [0, 0, 0],
    );
  });

  testWidgets('Test shows which steps would run before it runs them', (
    tester,
  ) async {
    final kit = PageKit(statusBar: true);
    final table = await showBudget(tester, kit, rows: expenses);
    final plain = flagLarge(table);
    kit.fake.automations.add(
      automationOf(
        table,
        BridgeAutomationSetup(
          name: plain.name,
          trigger: plain.trigger,
          conditions: const [],
          steps: const [
            BridgeStep(
              kind: .notify,
              cells: [],
              message: 'Large',
              onlyIf: [BridgeFilter(field: 'amount', matches: .notEmpty)],
            ),
          ],
        ),
      ),
    );
    await turnOn(tester, kit);
    await openAutomations(tester);
    await tap(tester, find.text('Flag large expenses'));

    kit.fake.testPlanValue = const BridgeTestPlan(
      title: 'Groceries',
      steps: [
        BridgePlannedStep(what: 'set “Paid”'),
        BridgePlannedStep(
          what: 'show a notification',
          skipped: 'only if “Amount” is not empty',
        ),
      ],
    );
    await tap(tester, find.text('Test'));
    expectOne(find.text('Test with “Groceries”?'));
    expectOne(find.text('Step 1, set “Paid”'));
    expectOne(
      find.text('Step 2, show a notification: only if “Amount” is not empty'),
    );
    expect(kit.fake.tested, isEmpty);
    await tap(tester, find.text('Run'));
    expect(kit.fake.tested, ['a1']);

    kit.fake.testPlanValue = const BridgeTestPlan(
      title: 'Groceries',
      steps: [
        BridgePlannedStep(
          what: 'show a notification',
          skipped: 'only if “Amount” is not empty',
        ),
        BridgePlannedStep(what: 'set “Paid”'),
      ],
      failure: 'the condition of step 2 uses a field that was deleted',
    );
    await tap(tester, find.text('Test'));
    expectOne(find.textContaining('uses a field that was deleted'));
    expectOne(find.text('Skipped'));
    expectNone(find.text('Runs'));
    await tap(tester, find.text('Run'));
    expect(kit.fake.tested, ['a1']);
  });

  testWidgets('Last run says why the run stopped', (tester) async {
    final kit = PageKit(statusBar: true);
    final table = await showBudget(tester, kit);
    kit.fake.automations.add(
      BridgeWorkspaceAutomation(
        id: 'a1',
        setup: flagLarge(table),
        on_: true,
        owner: table,
        role: canEdit,
        last: const BridgeLastRun(
          at: 0,
          set_: 0,
          added: 0,
          pages: 0,
          notified: 0,
          stopped: 'its condition uses a field that was deleted',
        ),
        missing: const [],
      ),
    );
    await turnOn(tester, kit);
    await openAutomations(tester);
    await tap(tester, find.text('Flag large expenses'));
    expectOne(
      find.textContaining(
        'stopped: its condition uses a field that was deleted',
      ),
    );
    expectNone(find.textContaining('changed nothing'));
  });

  const parts = ['Name', 'Amount', 'Paid'];

  Future<PageKit> showHeld(WidgetTester tester) async {
    final kit = PageKit(statusBar: true);
    final table = await showBudget(tester, kit);
    kit.fake.automations.add(
      automationOf(
        table,
        BridgeAutomationSetup(
          name: 'Held',
          trigger: BridgeTrigger(
            kind: .fieldChanged,
            table: table,
            field: 'amount',
          ),
          conditions: [
            for (final part in parts)
              BridgeFilter(field: part.toLowerCase(), matches: .notEmpty),
          ],
          steps: [
            for (final part in parts)
              BridgeStep(
                kind: .set_,
                field: part.toLowerCase(),
                value: cell(.empty),
                cells: const [],
              ),
          ],
        ),
      ),
    );
    await turnOn(tester, kit);
    await openAutomations(tester);
    await tap(tester, find.text('Held'));
    kit.fake.gate = Completer();
    kit.fake.gatedKinds = {.setAutomation};
    return kit;
  }

  Future<void> release(WidgetTester tester, PageKit kit) async {
    kit.fake.gate!.complete();
    kit.fake.gate = null;
    await tester.pumpAndSettle();
  }

  for (final (line, token, left) in [
    (
      'condition',
      'condition field',
      (BridgeAutomationSetup setup) =>
          setup.conditions.map((condition) => condition.field),
    ),
    (
      'step',
      'set field',
      (BridgeAutomationSetup setup) => setup.steps.map((step) => step.field),
    ),
  ]) {
    List<String> shown(WidgetTester tester) => [
      for (final shown in tester.widgetList<Token>(find.byType(Token)))
        if (shown.name.startsWith(token)) shown.label,
    ];
    Finder remove(int index) => find.byKey(Key('remove $line $index'));
    Future<void> removeOf(WidgetTester tester, String part) =>
        tap(tester, remove(shown(tester).indexOf(part)));

    testWidgets('each removed $line is the one shown while a save waits', (
      tester,
    ) async {
      final kit = await showHeld(tester);
      await removeOf(tester, 'Name');
      expect(shown(tester), ['Amount', 'Paid']);
      await removeOf(tester, 'Amount');
      expect(shown(tester), ['Paid']);
      await removeOf(tester, 'Paid');
      expect(remove(0), findsNothing);
      await release(tester, kit);
      expect(left(kit.fake.automations.single.setup), isEmpty);
      expect(remove(0), findsNothing);
    });

    testWidgets('a second press on a removed $line removes nothing else', (
      tester,
    ) async {
      final kit = await showHeld(tester);
      await tester.tap(remove(0));
      await tap(tester, remove(0));
      expect(shown(tester), ['Amount', 'Paid']);
      await tester.tap(remove(1));
      await tap(tester, remove(1));
      expect(shown(tester), ['Amount']);
      await release(tester, kit);
      expect(left(kit.fake.automations.single.setup), ['amount']);
    });

    testWidgets('a refused removal of a $line shows it again', (tester) async {
      final kit = await showHeld(tester);
      kit.fake.refuseNext = 1;
      await removeOf(tester, 'Name');
      await release(tester, kit);
      expect(shown(tester), parts);
      await removeOf(tester, 'Amount');
      expect(left(kit.fake.automations.single.setup), ['name', 'paid']);
      expect(shown(tester), ['Name', 'Paid']);
    });
  }

  testWidgets('cells added to a new row while a save waits are all kept', (
    tester,
  ) async {
    final kit = await showHeld(tester);
    await choose(tester, 'add action', 'add a row');
    for (final part in parts) {
      final add = find.byKey(const Key('token add cell 3'));
      await tester.ensureVisible(add);
      await tap(tester, add);
      await tap(tester, inside(find.byType(Menu), find.text(part)));
    }
    final typed = find.byKey(const Key('cell value 3 0'));
    await tester.ensureVisible(typed);
    await tester.enterText(typed, 'Rent');
    await tester.testTextInput.receiveAction(.done);
    await tester.tap(find.byKey(const Key('remove cell 3 2')));
    await tester.tap(find.byKey(const Key('remove cell 3 2')));
    await release(tester, kit);
    expect(
      _described(kit.fake.automations.single.setup, kit.fake).last,
      'addRow Expenses name=Rent amount=0.0',
    );
  });

  testWidgets('a trigger chosen while an earlier one saves stays chosen', (
    tester,
  ) async {
    final kit = await showHeld(tester);
    Future<void> chooseField(String part) async {
      await tap(tester, find.byKey(const Key('token field')));
      await tap(tester, inside(find.byType(Menu), find.text(part)));
    }

    String field() => tester
        .widgetList<Token>(find.byType(Token))
        .singleWhere((token) => token.name == 'field')
        .label;

    await chooseField('Name');
    await chooseField('Paid');
    final earlier = kit.fake.gate!;
    kit.fake.gate = Completer();
    earlier.complete();
    await tester.pumpAndSettle();
    expect(field(), 'Paid');
    await release(tester, kit);
    expect(kit.fake.automations.single.setup.trigger!.field, 'paid');

    kit.fake.refuseNext = 1;
    await chooseField('Name');
    expect(field(), 'Paid', reason: 'a refused trigger is taken back');
  });

  Future<void> press(WidgetTester tester, String name) async {
    final button = find.byKey(Key(name));
    await tester.ensureVisible(button);
    await tap(tester, button);
  }

  BridgeAutomationSetup saved(PageKit kit) => kit.fake.automations.single.setup;

  Iterable<String> conditions(PageKit kit) =>
      saved(kit).conditions.map((kept) => kept.field);

  testWidgets(
    'a name and an order given elsewhere survive removals saved late',
    (tester) async {
      final kit = await showHeld(tester);
      final acknowledged = kit.fake.ackGate = Completer();
      await release(tester, kit);
      for (final _ in parts) {
        await press(tester, 'remove condition 0');
      }
      final now = saved(kit);
      expect(now.conditions, hasLength(2));
      unawaited(
        kit.fake.apply(
          mutation: mutation(
            .setAutomation,
            automation: 'a1',
            automationSetup: BridgeAutomationSetup(
              name: 'Elsewhere',
              trigger: now.trigger,
              conditions: now.conditions.reversed.toList(),
              steps: now.steps,
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      kit.fake.ackGate = null;
      acknowledged.complete();
      await tester.pumpAndSettle();
      expect(saved(kit).name, 'Elsewhere');
      expect(conditions(kit), ['paid', 'amount']);
      expectOne(find.textContaining('Changes made after it were dropped too'));
    },
  );

  testWidgets('a refused first trigger can be chosen again', (tester) async {
    final kit = PageKit(statusBar: true);
    final table = await showBudget(tester, kit);
    await openAutomations(tester);
    await tap(tester, find.text('New Automation'));
    kit.fake.refuseNext = 1;
    await choose(tester, 'when', 'a row is added');
    await choose(tester, 'table', 'Expenses');
    expect(saved(kit).trigger, isNull);
    await choose(tester, 'table', 'Expenses');
    expect(saved(kit).trigger?.table, table);
  });

  testWidgets('leaving an untouched name keeps the one given elsewhere', (
    tester,
  ) async {
    final kit = await showHeld(tester);
    await release(tester, kit);
    final field = find.byKey(const Key('automation name'));
    String? shown() => tester.widget<TextField>(field).controller?.text;
    Future<void> renamedElsewhere(String name) async {
      final now = saved(kit);
      await kit.fake.apply(
        mutation: mutation(
          .setAutomation,
          automation: 'a1',
          automationSetup: BridgeAutomationSetup(
            name: name,
            trigger: now.trigger,
            conditions: now.conditions,
            steps: now.steps,
          ),
        ),
      );
      await tester.pumpAndSettle();
    }

    await tap(tester, field);
    await renamedElsewhere('Elsewhere');
    expect(shown(), 'Elsewhere');
    tester.binding.focusManager.primaryFocus?.unfocus();
    await tester.pumpAndSettle();
    expect(saved(kit).name, 'Elsewhere');

    await rename(tester, 'Mine');
    expect(saved(kit).name, 'Mine');
    await renamedElsewhere('Again');
    expect(shown(), 'Again');
  });

  testWidgets('a refused name gives way to the saved one', (tester) async {
    final kit = await showHeld(tester);
    final field = find.byKey(const Key('automation name'));
    Future<void> rename(String name) async {
      await tester.enterText(field, name);
      await tester.testTextInput.receiveAction(.done);
      await tester.pumpAndSettle();
    }

    String? shown() => tester.widget<TextField>(field).controller?.text;

    kit.fake.refuseNext = 1;
    await rename('Draft');
    await release(tester, kit);
    expect(shown(), 'Held');

    kit.fake
      ..gate = Completer()
      ..refuseNext = 1;
    await rename('Draft');
    await tester.enterText(field, 'Newer');
    await release(tester, kit);
    expect(shown(), 'Newer');
  });
}
