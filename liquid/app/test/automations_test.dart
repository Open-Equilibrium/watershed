import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/menu.dart';
import 'package:liquid/src/rust/api/automation.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/workspace/automation_tokens.dart';
import 'package:liquid/src/workspace/table_cells.dart';
import 'package:liquid/src/workspace/workspace_templates.dart';

import 'core_kit.dart';
import 'core_workspace.dart';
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

const flagged = BridgeStep(
  kind: .notify,
  cells: [],
  message: 'Large expense: {name}',
);

String addAutomation(
  CoreKit kit,
  String name, {
  BridgeTrigger? trigger,
  List<BridgeFilter> conditions = const [],
  List<BridgeStep> steps = const [flagged],
}) => kit
    .change(
      mutation(
        .createAutomation,
        automationSetup: BridgeAutomationSetup(
          name: name,
          trigger:
              trigger ??
              BridgeTrigger(
                kind: .fieldChanged,
                table: kit.core.tables.first.id,
                field: kit.id('amount'),
              ),
          conditions: conditions,
          steps: [for (final step in steps) _filled(kit, step)],
        ),
      ),
    )
    .automation!;

BridgeStep _filled(CoreKit kit, BridgeStep step) => BridgeStep(
  kind: step.kind,
  field: step.field,
  value: step.value,
  table: step.table,
  cells: step.cells,
  message: step.message?.replaceAll('{name}', '{${kit.id('name')}}'),
  template: step.template,
  area: step.area,
  parent: step.parent,
  assign: step.assign,
  onlyIf: step.onlyIf,
);

Future<String> showBudget(
  WidgetTester tester,
  CoreKit kit, {
  List<BridgeRow> rows = const [],
  List<BridgeField> fields = buttonFields,
}) async {
  await kit.show(tester, [TablePart(rows, fields: fields)]);
  return kit.core.tables.single.id;
}

Future<void> openAutomations(WidgetTester tester) =>
    tap(tester, find.byKey(const Key('sidebar automations')));

Future<void> choose(WidgetTester tester, String token, String choice) async {
  final shown = find.byKey(Key('token $token'));
  await tap(tester, shown);
  final menu = find.ancestor(of: shown, matching: find.byType(Token));
  await tap(
    tester,
    find.descendant(of: menu, matching: find.text(choice)).last,
  );
}

BridgeAutomationSetup lastSetup(CoreKit kit) =>
    kit.applied(.setAutomation).last.automationSetup!;

BridgeWorkspaceAutomation automation(CoreKit kit) =>
    kit.core.ask(.automations).automations.single;

BridgeAutomationSetup saved(CoreKit kit) => automation(kit).setup;

final _id = RegExp('[0-9a-f]{32}');

String named(CoreKit kit, String text) =>
    text.replaceAllMapped(_id, (id) => kit.nameOf(id[0])!);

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

List<String> _described(BridgeAutomationSetup setup, CoreKit kit) {
  final tables = {for (final table in kit.core.tables) table.id: table.name};
  final areas = {for (final area in kit.core.areas) area.id: area.name};
  return [
    for (final line in [
      [
        'when',
        setup.trigger?.kind.name,
        ?setup.trigger?.field,
        ?tables[setup.trigger?.table],
      ],
      for (final test in setup.conditions)
        [test.field, test.matches.name, _cell(test.value)],
      for (final step in setup.steps)
        [
          step.kind.name,
          ?tables[step.table],
          ?step.field,
          if (step.value != null) _cell(step.value),
          for (final cell in step.cells)
            if (!cell.fromRow)
              '${cell.field}=${cell.from == null ? _cell(cell.value) : '<${cell.from}'}',
          ?step.message,
          if (areas[step.area] case final area?) 'in $area',
          if (step.parent != null) 'under a Page',
        ],
    ])
      named(kit, line.join(' ')),
  ];
}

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
    final kit = CoreKit(statusBar: true);
    final table = await showBudget(tester, kit);
    await openAutomations(tester);

    kit.core.refuseKinds = {.createAutomation};
    await tap(tester, find.text('New Automation'));
    expectOne(find.textContaining('Liquid did not save this change'));
    expectOne(find.text('New Automation'));

    kit.core.refuseKinds = {};
    await tap(tester, find.text('New Automation'));
    expect(kit.applied(.createAutomation), hasLength(1));

    await choose(tester, 'when', 'a field changes');
    await choose(tester, 'table', 'Expenses');
    await choose(tester, 'field', 'Amount');
    expect(
      lastSetup(kit).trigger,
      BridgeTrigger(kind: .fieldChanged, table: table, field: kit.id('amount')),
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
      (kit.nameOf(paid.field), paid.matches, paid.value?.checked),
      ('paid', BridgeMatch.is_, true),
    );
    expectOne(find.byKey(const Key('token test 0')));
    expectOne(find.text('is ticked'));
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
    expect(
      named(kit, lastSetup(kit).steps.single.message!),
      'Large expense: {name}',
    );

    await choose(tester, 'add action', 'set a field');
    await choose(tester, 'set field 1', 'Category');
    await choose(tester, 'set value 1', 'Home');
    final set = lastSetup(kit).steps.last;
    expect(
      (set.kind, kit.nameOf(set.field), kit.nameOf(set.value?.text)),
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
      final kit = CoreKit(statusBar: true);
      final table = await showBudget(tester, kit, rows: expenses);
      final flag = BridgeTrigger(
        kind: .clicked,
        table: table,
        field: kit.id('flag'),
      );
      addAutomation(kit, 'Flag large expenses', trigger: flag);
      await tester.pumpAndSettle();
      await tester.tap(kit.inTable(find.byType(CellButton)).first);
      await tester.pump();
      expectOne(find.text('Large expense: Groceries'));
      await tester.pump(const Duration(seconds: 6));
      await tester.pumpAndSettle();
      expectNone(find.text('Large expense: Groceries'));

      final pay = addAutomation(
        kit,
        'Pay',
        trigger: flag,
        steps: [
          BridgeStep(
            kind: .set_,
            field: kit.id('paid'),
            value: cell(.checkbox, checked: true),
            cells: const [],
          ),
        ],
      );
      kit.change(mutation(.setAutomationRole, automation: pay, role: canView));
      await tester.pumpAndSettle();
      await openAutomations(tester);
      await tap(tester, find.text('Pay'));
      await tester.tap(find.text('Test'));
      await tester.pump();
      expectOne(
        find.text('“Pay” did not run: its Role allows no Apply on “Expenses”'),
      );

      await tap(tester, find.byKey(const Key('automation on')));
      expect(
        kit.core
            .ask(.automations)
            .automations
            .singleWhere((automation) => automation.id == pay)
            .on_,
        isFalse,
      );
      await tester.pump(const Duration(seconds: 6));
    },
  );

  testWidgets('an added row sets a cell to a value or to the triggering row'
      's field', (tester) async {
    final kit = CoreKit(statusBar: true);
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
    expect(
      (kit.nameOf(copied.field), kit.nameOf(copied.from), copied.value),
      ('name', 'name', null),
    );
    await choose(tester, 'cell source 0 0', 'a value');
    expect(lastSetup(kit).steps.single.cells.single.from, isNull);
  });

  testWidgets('an added row links to the row that started it, while its field '
      'points at that Table', (tester) async {
    final kit = CoreKit(statusBar: true);
    BridgeField field(String id, String name, BridgeFieldKind kind) =>
        BridgeField(
          id: id,
          name: name,
          kind: kind,
          options: const [],
          formula: '',
          several: kind == .link,
        );
    await kit.show(tester, [
      const TablePart([], fields: buttonFields),
      TablePart(
        const [],
        name: 'Receipts',
        fields: [
          field('receipt', 'Receipt', .text),
          field('expense', 'Expense', .link),
          field('part', 'Part of', .link),
          field('loose', 'Loose', .link),
        ],
      ),
    ]);
    for (final (from, to) in [('expense', 0), ('part', 1)]) {
      kit.change(
        mutation(
          .setFieldLink,
          block: kit.blockAt(1),
          field: kit.id(from),
          link: kit.blockAt(to),
        ),
      );
    }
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
    expect(token('add cell 0'), 'add cell 0: cell+ [Receipt, Expense]');
    await choose(tester, 'add cell 0', 'Expense');
    final cell = lastSetup(kit).steps.single.cells.single;
    expect(
      (kit.nameOf(cell.field), cell.fromRow, cell.from, cell.value),
      ('expense', true, null, null),
    );
    expect(token('cell source 0 0'), 'cell source 0 0: this row* [<this row>]');
    expectNone(find.byKey(const Key('token cell value 0 0')));

    await tap(tester, find.byKey(const Key('token table')));
    await tap(tester, inside(find.byType(Menu), find.text('Receipts')));
    expect(lastSetup(kit).steps.single.cells, isEmpty);
    expect(token('add cell 0'), 'add cell 0: cell+ [Receipt, Part of]');
  });

  testWidgets('a Create a Page step fills the row’s own Page, or names an '
      'area, a Page and the title field', (tester) async {
    final kit = CoreKit(statusBar: true);
    await showBudget(tester, kit);
    await kit.workspace.templates.save(kit.page, nothingCopied);
    await tester.pumpAndSettle();
    final area = kit.core.areas.single.id;
    final template = kit.core
        .pagesOf(area)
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
    expect(kit.nameOf(lastSetup(kit).steps.single.field), 'name');
  });

  testWidgets('a field of several values is tested for any of them, and a step '
      'adds one and removes another', (tester) async {
    final kit = CoreKit(statusBar: true);
    await showBudget(
      tester,
      kit,
      fields: [
        for (final field in expenseFields)
          changedField(field, several: field.id == 'category'),
      ],
    );
    List<String?>? options(BridgeCell? cell) =>
        cell?.options.map(kit.nameOf).toList();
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
    expect(options(condition.value), ['food', 'home']);

    await choose(tester, 'add action', 'add or remove values');
    await choose(tester, 'remove values 0', 'Home');
    var step = lastSetup(kit).steps.single;
    expect(
      (step.kind, kit.nameOf(step.field)),
      (BridgeStepKind.change, 'category'),
    );
    expect(options(step.value), ['food']);
    expect(options(step.remove), ['home']);
    await choose(tester, 'only if 0', 'Category');
    await choose(tester, 'test 0 0', 'contains none of');
    await choose(tester, 'value 0 0', 'Home');
    step = lastSetup(kit).steps.single;
    expect(step.onlyIf.single.matches, BridgeMatch.noneOf);
    expect(options(step.onlyIf.single.value), ['food', 'home']);
    expect(
      options(lastSetup(kit).conditions.single.value),
      options(condition.value),
    );
    expect(options(step.remove), ['home']);
    await tap(tester, find.byKey(const Key('token add values 0')));
    await tap(tester, inside(find.byType(Menu), find.text('Home')));
    step = lastSetup(kit).steps.single;
    expect(options(step.value), ['food', 'home']);
    expect(options(step.remove), isEmpty);
  });

  testWidgets('a formula field is tested as the kind of its last value', (
    tester,
  ) async {
    final kit = CoreKit(statusBar: true);
    await kit.show(tester, [
      TablePart(
        expenseRows,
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
      (kit.nameOf(condition.field), condition.matches, condition.value?.text),
      ('label', BridgeMatch.contains, 'big'),
    );
  });

  testWidgets('a value is typed and shown as the region writes it', (
    tester,
  ) async {
    final kit = CoreKit(statusBar: true);
    await showBudget(tester, kit);
    await openAutomations(tester);
    await tap(tester, find.text('New Automation'));
    await choose(tester, 'when', 'a field changes');
    await choose(tester, 'table', 'Expenses');
    await choose(tester, 'field', 'Amount');
    Future<void> enter(String text) async {
      await tester.enterText(find.byKey(const Key('value 0')), text);
      await tester.testTextInput.receiveAction(.done);
      await tester.pumpAndSettle();
    }

    await choose(tester, 'add condition', 'Amount');
    await choose(tester, 'test 0', 'is more than');
    await enter('1,234.5');
    expect(lastSetup(kit).conditions.single.value?.number, 1234.5);
    expectOne(find.text('1,234.5'));

    await choose(tester, 'condition field 0', 'Date');
    await choose(tester, 'test 0', 'is before');
    await enter('12/1/2026');
    expect(lastSetup(kit).conditions.single.value?.text, '2026-12-01');
    expectOne(find.text('Dec 1, 2026'));
    await enter('soon');
    expectOne(find.text('Type a date as Nov 30, 2026.'));
    expect(lastSetup(kit).conditions.single.value?.text, '2026-12-01');
  });

  testWidgets('an option removed turns its Automation off and says which '
      'option went', (tester) async {
    final kit = CoreKit(statusBar: true);
    final table = await showBudget(tester, kit);
    final review = kit
        .change(
          mutation(
            .addOption,
            block: table,
            field: kit.id('category'),
            text: 'Review',
            color: 5,
          ),
        )
        .option!;
    addAutomation(
      kit,
      'Flag large expenses',
      conditions: [
        BridgeFilter(
          field: kit.id('category'),
          matches: .is_,
          value: cell(.select, text: review),
        ),
      ],
    );
    kit.change(
      mutation(
        .removeOption,
        block: table,
        field: kit.id('category'),
        option: review,
      ),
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

  Future<CoreKit> showSentence(WidgetTester tester, {bool gone = false}) async {
    final kit = CoreKit(statusBar: true);
    final table = await showBudget(tester, kit);
    BridgeApplied added(String name, BridgeFieldKind kind) => kit.change(
      mutation(
        .addField,
        block: table,
        last: true,
        text: name,
        fieldKind: kind,
      ),
    );
    final date = gone ? added('Gone', .date) : null;
    final row = gone ? added('Gone row', .link) : null;
    if (row != null) {
      kit.change(
        mutation(.setFieldLink, block: table, field: row.field, link: table),
      );
    }
    final removed = date?.field;
    await kit.workspace.templates.save(kit.page, nothingCopied);
    await tester.pumpAndSettle();
    final area = kit.core.areas.single.id;
    final template = kit.core
        .pagesOf(area)
        .singleWhere((page) => page.template)
        .id;
    BridgeFilter test(String field, BridgeMatch matches, [BridgeCell? value]) =>
        BridgeFilter(field: kit.id(field), matches: matches, value: value);
    addAutomation(
      kit,
      'All of it',
      conditions: [
        test('name', .contains, cell(.text, text: 'rent')),
        test('amount', .above, cell(.number, number: 500)),
        test('date', .below, cell(.date, text: '2026-11-01')),
        test('category', .is_, cell(.select, text: kit.id('food'))),
        test('paid', .is_, cell(.checkbox, checked: false)),
        if (removed != null) BridgeFilter(field: removed, matches: .notEmpty),
      ],
      steps: [
        BridgeStep(
          kind: .set_,
          field: kit.id('category'),
          value: cell(.select, text: kit.id('home')),
          cells: const [],
        ),
        BridgeStep(
          kind: .addRow,
          table: table,
          cells: [
            BridgeStepCell(
              field: kit.id('name'),
              value: cell(.text, text: 'Copy'),
            ),
            BridgeStepCell(field: kit.id('amount'), from: kit.id('amount')),
            BridgeStepCell(
              field: kit.id('date'),
              from: removed ?? kit.id('date'),
            ),
            if (row != null) BridgeStepCell(field: row.field!, fromRow: true),
          ],
        ),
        BridgeStep(
          kind: .createPage,
          template: template,
          area: area,
          parent: kit.page,
          field: kit.id('name'),
          cells: const [],
        ),
        const BridgeStep(kind: .notify, cells: [], message: 'Paid {name}'),
      ],
    );
    for (final adding in [?row, ?date]) {
      kit.core.now((bridge) => bridge.revert(actions: [adding.action]));
    }
    await tester.pumpAndSettle();
    await openAutomations(tester);
    await tap(tester, find.text('All of it'));
    return kit;
  }

  testWidgets('the sentence names each part, its state and its choices', (
    tester,
  ) async {
    await showSentence(tester, gone: true);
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
        'test 2: is before [is, is in, <is before>, is after, is between, is '
            'empty, is not empty]',
        'condition field 3: Category* [Name, Date, <Category>, Amount, Paid]',
        'test 3: is [<is>, is not, is empty, is not empty]',
        'value 3: Food [<Food>, Home]',
        'condition field 4: Paid* [Name, Date, Category, Amount, <Paid>]',
        'test 4: is not ticked [is ticked, <is not ticked>]',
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
        'page template 2: * [<Untitled>, Content calendar, CRM, Ticket board]',
        'page area 2: Private* [This row, <A separate Page in Private>]',
        'page parent 2: * [no Page, <Untitled>]',
        "page title 2: Name* [the template's title, <Name>]",
        'only if 2: only if+ [Name, Date, Category, Amount, Paid]',
        'only if 3: only if+ [Name, Date, Category, Amount, Paid]',
        'add action: action+ [set a field, add a row, change rows, '
            'assign to an agent, create a Page, show a notification]',
        'runs as: Can edit [Can manage, <Can edit>, Can suggest, Can comment, '
            'Can view]',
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
    var before = _described(saved(kit), kit);
    Future<void> change(String what, Finder found, [String? choice]) async {
      await tester.ensureVisible(found);
      await tap(tester, found);
      if (choice != null) {
        await tap(tester, inside(find.byType(Menu), find.text(choice)));
      }
      final after = _described(lastSetup(kit), kit);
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
      ('test 4', 'is ticked'),
      ('add condition', 'Category'),
      ('set value 0', 'empty'),
      ('set field 0', 'Paid'),
      ('set value 0', 'ticked'),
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
      'test 4, is ticked: paid is_ false → paid is_ true',
      'add condition, Category:  → category notEmpty none',
      'set value 0, empty: set_ category home → set_ category empty',
      'set field 0, Paid: set_ category empty → set_ paid empty',
      'set value 0, ticked: set_ paid empty → set_ paid true',
      'cell source 1 1, a value: addRow Expenses name=Copy amount=<amount '
          'date=<date → addRow Expenses name=Copy amount=0.0 date=<date',
      'cell source 1 0, Name: addRow Expenses name=Copy amount=0.0 '
          'date=<date → addRow Expenses name=<name amount=0.0 date=<date',
      'cell field 1 0, Amount: addRow Expenses name=<name amount=0.0 '
          'date=<date → addRow Expenses amount=0.0 amount=0.0 date=<date',
      'add cell 1, Paid: addRow Expenses amount=0.0 amount=0.0 date=<date '
          '→ addRow Expenses amount=0.0 amount=0.0 date=<date paid=false',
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
          'below 2026-11-01; category is_ home; paid is_ true; category notEmpty none; addRow Expenses amount=0.0 amount=0.0 '
          'date=<date paid=false; createPage name in Archive; notify Paid {name} → '
          'when rowAdded Trips; addRow Expenses amount=0.0 amount=0.0 paid=false; '
          'createPage in Archive; notify Paid {Name}',
      'row table: addRow Expenses amount=0.0 amount=0.0 paid=false → addRow Trips',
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
        '${kit.nameOf(kept.field)} ${kept.matches.name} ${kept.value?.number}',
    ];
    final top = saved(kit).conditions.length;

    await pick('only if 0', 'Amount');
    await pick('test 0 0', 'is more than');
    await tester.enterText(find.byKey(const Key('value 0 0')), '500');
    await tester.testTextInput.receiveAction(.done);
    await tester.pumpAndSettle();
    expect(onlyIf(0), ['amount above 500.0']);
    expectOne(find.byKey(const Key('token condition field 0 0')));

    await pick('set value 0', 'Food');
    expect(kit.nameOf(lastSetup(kit).steps.first.value?.text), 'food');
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
    final kit = CoreKit(statusBar: true);
    final table = await showBudget(tester, kit, rows: expenses);
    final extra = kit.change(
      mutation(
        .addField,
        block: table,
        last: true,
        text: 'Extra',
        fieldKind: .text,
      ),
    );
    final paid = BridgeStep(
      kind: .set_,
      field: kit.id('paid'),
      value: cell(.checkbox, checked: true),
      cells: const [],
    );
    BridgeStep tell(BridgeFilter test) => BridgeStep(
      kind: .notify,
      cells: const [],
      message: 'Large',
      onlyIf: [test],
    );
    final noAmount = tell(
      BridgeFilter(field: kit.id('amount'), matches: .empty),
    );
    addAutomation(kit, 'Flag large expenses', steps: [paid, noAmount]);
    await tester.pumpAndSettle();
    await openAutomations(tester);
    await tap(tester, find.text('Flag large expenses'));
    int tested() => kit.core.called('test').length;
    final title = kit.core
        .rowsOf(table)
        .last
        .cells
        .firstWhere((cell) => cell.field == kit.id('name'))
        .value
        .text!;

    await tap(tester, find.text('Test'));
    expectOne(find.text('Test with “$title”?'));
    expectOne(find.text('Step 1, set “Paid”'));
    expectOne(
      find.text('Step 2, show a notification: only if “Amount” is empty'),
    );
    expect(tested(), 0);
    await tap(tester, find.text('Run'));
    expect(tested(), 1);

    final now = saved(kit);
    kit
      ..change(
        mutation(
          .setAutomation,
          automation: automation(kit).id,
          automationSetup: BridgeAutomationSetup(
            name: now.name,
            trigger: now.trigger,
            conditions: const [],
            steps: [
              noAmount,
              tell(BridgeFilter(field: extra.field!, matches: .notEmpty)),
            ],
          ),
        ),
      )
      ..core.now((bridge) => bridge.revert(actions: [extra.action]));
    await tester.pumpAndSettle();
    await tap(tester, find.text('Test'));
    expectOne(
      find.textContaining(
        'the condition of step 2 uses a field that was deleted',
      ),
    );
    expectOne(find.text('Skipped'));
    expectNone(find.text('Runs'));
    await tap(tester, find.text('Run'));
    expect(tested(), 1);
  });

  testWidgets('Last run says why the run stopped', (tester) async {
    final kit = CoreKit(statusBar: true);
    final table = await showBudget(tester, kit, rows: expenses);
    final amount = kit.id('amount');
    addAutomation(
      kit,
      'Flag large expenses',
      conditions: [
        BridgeFilter(
          field: amount,
          matches: .above,
          value: cell(.number, number: 500),
        ),
      ],
    );
    kit
      ..change(
        mutation(.setFieldKind, block: table, field: amount, fieldKind: .text),
      )
      ..change(
        mutation(
          .setCell,
          block: table,
          row: kit.id(expenses.first.id),
          field: amount,
          cell: cell(.text, text: '600'),
        ),
      );
    await tester.pumpAndSettle();
    await openAutomations(tester);
    await tap(tester, find.text('Flag large expenses'));
    expectOne(
      find.textContaining(
        'stopped: its condition uses “Amount”, whose type was changed',
      ),
    );
    expectNone(find.textContaining('changed nothing'));
  });

  const parts = ['Name', 'Amount', 'Paid'];

  Future<CoreKit> showHeld(WidgetTester tester) async {
    final kit = CoreKit(statusBar: true);
    await showBudget(tester, kit);
    addAutomation(
      kit,
      'Held',
      conditions: [
        for (final part in parts)
          BridgeFilter(field: kit.id(part.toLowerCase()), matches: .notEmpty),
      ],
      steps: [
        for (final part in parts)
          BridgeStep(
            kind: .set_,
            field: kit.id(part.toLowerCase()),
            value: cell(.empty),
            cells: const [],
          ),
      ],
    );
    await tester.pumpAndSettle();
    await openAutomations(tester);
    await tap(tester, find.text('Held'));
    kit.core.gate = Completer();
    kit.core.gatedKinds = {.setAutomation};
    return kit;
  }

  Future<void> release(WidgetTester tester, CoreKit kit) async {
    kit.core.gate!.complete();
    kit.core.gate = null;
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
      expect(left(saved(kit)), isEmpty);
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
      expect(left(saved(kit)).map(kit.nameOf), ['amount']);
    });

    testWidgets('a refused removal of a $line shows it again', (tester) async {
      final kit = await showHeld(tester);
      kit.core.refuseNext = 1;
      await removeOf(tester, 'Name');
      await release(tester, kit);
      expect(shown(tester), parts);
      await removeOf(tester, 'Amount');
      expect(left(saved(kit)).map(kit.nameOf), ['name', 'paid']);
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
      _described(saved(kit), kit).last,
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
    final earlier = kit.core.gate!;
    kit.core.gate = Completer();
    earlier.complete();
    await tester.pumpAndSettle();
    expect(field(), 'Paid');
    await release(tester, kit);
    expect(kit.nameOf(saved(kit).trigger!.field), 'paid');

    kit.core.refuseNext = 1;
    await chooseField('Name');
    expect(field(), 'Paid', reason: 'a refused trigger is taken back');
  });

  Future<void> press(WidgetTester tester, String name) async {
    final button = find.byKey(Key(name));
    await tester.ensureVisible(button);
    await tap(tester, button);
  }

  Iterable<String> conditions(CoreKit kit) =>
      saved(kit).conditions.map((kept) => kit.nameOf(kept.field)!);

  testWidgets(
    'a name and an order given elsewhere survive removals saved late',
    (tester) async {
      final kit = await showHeld(tester);
      final acknowledged = kit.core.ackGate = Completer();
      await release(tester, kit);
      for (final _ in parts) {
        await press(tester, 'remove condition 0');
      }
      final now = saved(kit);
      expect(now.conditions, hasLength(2));
      kit.change(
        mutation(
          .setAutomation,
          automation: automation(kit).id,
          automationSetup: BridgeAutomationSetup(
            name: 'Elsewhere',
            trigger: now.trigger,
            conditions: now.conditions.reversed.toList(),
            steps: now.steps,
          ),
        ),
      );
      await tester.pumpAndSettle();
      kit.core.ackGate = null;
      acknowledged.complete();
      await tester.pumpAndSettle();
      expect(saved(kit).name, 'Elsewhere');
      expect(conditions(kit), ['paid', 'amount']);
      expectOne(find.textContaining('Changes made after it were dropped too'));
    },
  );

  testWidgets('a refused first trigger can be chosen again', (tester) async {
    final kit = CoreKit(statusBar: true);
    final table = await showBudget(tester, kit);
    await openAutomations(tester);
    await tap(tester, find.text('New Automation'));
    kit.core.refuseNext = 1;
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
      kit.change(
        mutation(
          .setAutomation,
          automation: automation(kit).id,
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

    kit.core.refuseNext = 1;
    await rename('Draft');
    await release(tester, kit);
    expect(shown(), 'Held');

    kit.core
      ..gate = Completer()
      ..refuseNext = 1;
    await rename('Draft');
    await tester.enterText(field, 'Newer');
    await release(tester, kit);
    expect(shown(), 'Newer');
  });
}
