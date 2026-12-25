import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/automation.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/workspace/automation_tokens.dart';
import 'package:liquid/src/workspace/cell_values.dart';
import 'package:liquid/src/workspace/table_cells.dart';
import 'package:liquid/src/workspace/test_plan.dart';

import 'automations_test.dart';
import 'core_kit.dart';
import 'focus_kit.dart';

BridgeField _field(
  String id,
  String name,
  BridgeFieldKind kind, {
  bool several = false,
}) => BridgeField(
  id: id,
  name: name,
  kind: kind,
  options: [
    if (kind == .select) ...const [
      BridgeOption(id: 'open', name: 'Open', color: 5),
      BridgeOption(id: 'done', name: 'Done', color: 6),
    ],
  ],
  formula: '',
  several: several,
);

BridgeRow _row(String id, String field, String name) => BridgeRow(
  id: id,
  cells: [
    BridgeFieldCell(
      field: field,
      value: cell(.text, text: name),
    ),
  ],
  computed: const [],
);

Future<CoreKit> _trips(WidgetTester tester) async {
  final kit = CoreKit(statusBar: true);
  await kit.show(tester, [
    TablePart(
      [_row('oslo', 'trip', 'Oslo'), _row('rome', 'trip', 'Rome')],
      name: 'Trips',
      fields: [
        _field('trip', 'Trip name', .text),
        _field('next', 'Next', .link),
        _field('close', 'Close', .button),
      ],
    ),
    TablePart(
      [_row('visa', 'task', 'Visa'), _row('pack', 'task', 'Pack')],
      name: 'Tasks',
      fields: [
        _field('task', 'Task', .text),
        _field('for', 'For', .link, several: true),
        _field('status', 'Status', .select),
      ],
    ),
  ]);
  void linked(int table, String field, int to) => kit.change(
    mutation(
      .setFieldLink,
      block: kit.blockAt(table),
      field: kit.id(field),
      link: kit.blockAt(to),
    ),
  );
  void set(int table, String row, String field, BridgeCell value) => kit.change(
    mutation(
      .setCell,
      block: kit.blockAt(table),
      row: kit.id(row),
      field: kit.id(field),
      cell: value,
    ),
  );
  BridgeCell to(String row) =>
      linksValue([BridgeLinkedRow(id: kit.id(row), name: '')]);
  linked(0, 'next', 0);
  linked(1, 'for', 0);
  set(0, 'rome', 'next', to('oslo'));
  for (final task in ['visa', 'pack']) {
    set(1, task, 'for', to('rome'));
  }
  set(1, 'visa', 'status', textValue(.select, kit.id('open')));
  set(1, 'pack', 'status', textValue(.select, kit.id('done')));
  await tester.pumpAndSettle();
  return kit;
}

Future<void> _begin(WidgetTester tester) async {
  await openAutomations(tester);
  await tap(tester, find.text('New Automation'));
  await choose(tester, 'when', 'a button is clicked');
  await choose(tester, 'table', 'Trips');
  await choose(tester, 'field', 'Close');
  await choose(tester, 'add action', 'change rows');
  await choose(tester, 'row table 0', 'Tasks');
}

List<String> _offered(WidgetTester tester, String name) => [
  for (final (label, _, _)
      in tester
          .widgetList<Token>(find.byType(Token))
          .singleWhere((token) => token.name == name)
          .choices)
    label,
];

List<String> _struck(WidgetTester tester) => [
  for (final token in tester.widgetList<Token>(find.byType(Token)))
    if (token.danger) token.name,
];

void main() {
  testWidgets('a step says which rows of a Table change and how, and the test '
      'names them', (tester) async {
    final kit = await _trips(tester);
    await _begin(tester);
    expectOne(find.text('change every row in'));

    await choose(tester, 'add where 0', 'For');
    expectOne(find.text('is this row'));
    expectOne(find.text('change rows in'));
    await choose(tester, 'add where 0', 'Status');
    await choose(tester, 'test 0 where 1', 'is not');
    await choose(tester, 'value 0 where 1', 'Done');

    await choose(tester, 'add cell 0', 'For');
    expect(_offered(tester, 'cell source 0 0'), ['empty', 'this row', 'Next']);
    await choose(tester, 'cell change 0 0', 'remove');
    await choose(tester, 'add cell 0', 'For');
    expect(_offered(tester, 'cell change 0 1'), ['add']);
    await choose(tester, 'cell source 0 1', 'Next');
    await choose(tester, 'add cell 0', 'Status');
    await choose(tester, 'cell value 0 2', 'Done');
    expect(_offered(tester, 'add cell 0'), ['Task']);

    final step = lastSetup(kit).steps.single;
    expect(
      [
        for (final filter in step.filters)
          (kit.nameOf(filter.field), filter.matches, filter.value?.text),
      ],
      [
        ('for', BridgeMatch.thisRow, null),
        ('status', BridgeMatch.isNot, kit.id('done')),
      ],
    );
    expect(
      [
        for (final cell in step.cells)
          (
            kit.nameOf(cell.field),
            cell.change,
            cell.fromRow,
            kit.nameOf(cell.from),
            kit.nameOf(cell.value?.text),
          ),
      ],
      [
        ('for', BridgeCellChange.remove, true, null, null),
        ('for', BridgeCellChange.add, false, 'next', null),
        ('status', BridgeCellChange.set_, false, null, 'done'),
      ],
    );

    await tap(tester, find.text('Test'));
    expectOne(find.text('Step 1, change 1 row in “Tasks”'));
    for (final told in ['Visa', 'For: Rome → Oslo', 'Status: Open → Done']) {
      expectOne(
        find.descendant(
          of: find.byType(TestPlanSteps),
          matching: find.text(told),
        ),
      );
    }
    await tap(tester, find.text('Run'));
    expectOne(find.textContaining('changed 1 row'));
  });

  testWidgets('a condition that lost its field stays and can be chosen anew', (
    tester,
  ) async {
    final kit = await _trips(tester);
    await _begin(tester);
    await choose(tester, 'add where 0', 'Status');
    await choose(tester, 'add cell 0', 'Task');
    kit.change(
      mutation(.removeField, block: kit.blockAt(1), field: kit.id('status')),
    );
    await tester.pumpAndSettle();
    expect(automation(kit).on_, isFalse);
    expectOne(find.text('a removed field'));
    expectNone(find.text('change every row in'));

    await rename(tester, 'Renamed');
    expect(saved(kit).name, 'Renamed');
    await choose(tester, 'condition field 0 where 0', 'For');
    expect(saved(kit).steps.single.filters.single.matches, BridgeMatch.thisRow);
    expect(automation(kit).attention, isNull);
  });

  testWidgets('a field that was retyped is mended one part after the other', (
    tester,
  ) async {
    final kit = await _trips(tester);
    await _begin(tester);
    await choose(tester, 'add where 0', 'Status');
    await choose(tester, 'test 0 where 0', 'is');
    await choose(tester, 'add cell 0', 'Status');
    await choose(tester, 'cell value 0 0', 'Done');
    kit.change(
      mutation(
        .setFieldKind,
        block: kit.blockAt(1),
        field: kit.id('status'),
        fieldKind: .text,
      ),
    );
    await tester.pumpAndSettle();
    expect(automation(kit).on_, isFalse);
    expectOne(find.textContaining('its field “Status” of “Tasks” was changed'));
    expect(_struck(tester), ['condition field 0 where 0', 'cell field 0 0']);

    await rename(tester, 'Renamed');
    expect(saved(kit).name, 'Renamed');
    await choose(tester, 'condition field 0 where 0', 'For');
    expect(saved(kit).steps.single.filters.single.matches, BridgeMatch.thisRow);
    expect(automation(kit).attention?.kind, BridgeAttentionKind.fieldChanged);
    expect(_struck(tester), ['cell field 0 0']);
    await tap(tester, find.byKey(const Key('remove cell 0 0')));
    expect(saved(kit).steps.single.cells, isEmpty);
    expect(automation(kit).attention, isNull);
  });

  testWidgets('a change that adds is struck through once its field holds one', (
    tester,
  ) async {
    final kit = await _trips(tester);
    await _begin(tester);
    await choose(tester, 'add cell 0', 'For');
    await choose(tester, 'cell change 0 0', 'add');
    expect(_struck(tester), isEmpty);
    kit.change(
      mutation(
        .setFieldSeveral,
        block: kit.blockAt(1),
        field: kit.id('for'),
        on: false,
      ),
    );
    await tester.pumpAndSettle();
    expect(automation(kit).on_, isFalse);
    expect(_struck(tester), ['cell field 0 0']);
  });

  testWidgets('another Table for the button leaves no step that could mean '
      'every row', (tester) async {
    final kit = await _trips(tester);
    await _begin(tester);
    await choose(tester, 'add where 0', 'For');
    kit.change(
      mutation(
        .addField,
        block: kit.blockAt(1),
        last: true,
        text: 'Check',
        fieldKind: .button,
      ),
    );
    await tester.pumpAndSettle();
    await choose(tester, 'table', 'Tasks');
    await choose(tester, 'field', 'Check');
    expect(lastSetup(kit).steps, isEmpty);
  });

  testWidgets('one click changes the rows on the Page', (tester) async {
    final kit = await _trips(tester);
    await _begin(tester);
    await choose(tester, 'add where 0', 'For');
    await choose(tester, 'add cell 0', 'Status');
    await choose(tester, 'cell value 0 0', 'Done');
    await tester.sendKeyEvent(.escape);
    await tester.pumpAndSettle();
    await tap(tester, find.byType(CellButton).last);
    final rows = kit.core.ask(.rows, block: kit.blockAt(1)).rows;
    expect(
      [
        for (final row in rows)
          kit.nameOf(
            row.cells
                .firstWhere((held) => held.field == kit.id('status'))
                .value
                .text,
          ),
      ],
      ['done', 'done'],
    );
  });
}
