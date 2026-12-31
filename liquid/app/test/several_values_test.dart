import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:intl/intl.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/workspace/table_tabs.dart' show copiedTab;
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/workspace/cell_values.dart';
import 'package:liquid/src/workspace/page_views.dart';
import 'package:liquid/src/workspace/several_values.dart';
import 'package:liquid/src/workspace/table_cells.dart';
import 'package:liquid/src/workspace/table_data.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'core_kit.dart';
import 'focus_kit.dart';

const _labels = BridgeField(
  id: 'labels',
  name: 'Labels',
  kind: .select,
  options: [
    BridgeOption(id: 'customer', name: 'Customer', color: 0),
    BridgeOption(id: 'export', name: 'Export', color: 1),
    BridgeOption(id: 'safari', name: 'Safari', color: 2),
  ],
  formula: '',
  several: true,
);

BridgeRow _ticket(String id, String name, List<String> labels) => rowWith(id, {
  'name': cell(.text, text: name),
  if (labels.isNotEmpty) 'labels': optionsValue(labels),
});

final _tickets = [
  _ticket('t1', 'Slow export', ['customer', 'export']),
  _ticket('t2', 'Broken icon', ['safari']),
  _ticket('t3', 'New price list', []),
];

void main() {
  final kit = CoreKit();

  BridgeView view() => kit.views.single;

  Future<void> show(
    WidgetTester tester, {
    BridgeLayout layout = .table,
    List<BridgeRow>? rows,
  }) async {
    await kit.show(tester, [
      TablePart(rows ?? _tickets, fields: [expenseFields.first, _labels]),
    ]);
    if (layout == .table) return;
    kit.retab((tab) => copiedTab(tab, layout: layout));
    await tester.pumpAndSettle();
  }

  List<String> held(String row) => [
    for (final known in kit.core.rowsOf(view().block))
      if (known.id == kit.id(row))
        for (final kept in known.cells)
          if (kept.field == kit.id('labels'))
            for (final option in kept.value.options) kit.nameOf(option)!,
  ];

  Finder cellOf(String row, String field, {String? under}) => kit.inTable(
    find.byKey(
      ValueKey(
        'cell ${kit.id(row)}${under == null ? '' : '#${kit.id(under)}'} '
        '${kit.id(field)}',
      ),
    ),
  );
  final picker = find.byKey(const Key('select picker'));
  Finder inPicker(Finder finder) => inside(picker, finder);

  Future<void> openLabels(WidgetTester tester) => tap(
    tester,
    inside(
      around(
        inside(keyed('table columns'), find.text('Labels')),
        find.byType(Row),
      ).first,
      keyed('column menu'),
    ),
  );

  Finder column(String name) => find.ancestor(
    of: inside(find.byKey(const Key('column header')), find.text(name)),
    matching: find.byKey(const Key('board column')),
  );
  Finder card(String within, String name) => find.ancestor(
    of: inside(column(within), find.text(name)),
    matching: find.byKey(const Key('board card')),
  );

  Future<void> drag(WidgetTester tester, Finder from, Finder to) async {
    await tester.timedDrag(
      from,
      tester.getCenter(to) - tester.getCenter(from),
      const Duration(milliseconds: 400),
    );
    await tester.pumpAndSettle();
  }

  testWidgets('the picker stays open while values are added and removed, one '
      'change each', (tester) async {
    await show(tester);
    await tap(tester, cellOf('t2', 'labels'));
    await key(tester, .enter);
    await tap(tester, inPicker(find.text('Export')));
    await tap(tester, inPicker(find.text('Customer')));
    await tap(tester, inPicker(find.text('Safari')).last);
    expectOne(picker);
    expect(held('t2'), ['customer', 'export']);
    expect(
      [
        for (final change in kit.applied(.changeValues))
          [
            change.cell!.options.map(kit.nameOf).toList(),
            change.from!.options.map(kit.nameOf).toList(),
          ],
      ],
      [
        [
          ['export'],
          <String>[],
        ],
        [
          ['customer'],
          <String>[],
        ],
        [
          <String>[],
          ['safari'],
        ],
      ],
    );
  });

  testWidgets('⌫ in the empty field takes the last value back', (tester) async {
    await show(tester);
    await tap(tester, cellOf('t1', 'labels'));
    await pressKeys(tester, [.enter, .backspace]);
    expect(held('t1'), ['customer']);
    expectOne(picker);
  });

  testWidgets('a card dragged to another column changes the value it came from '
      'and keeps the others', (tester) async {
    await show(tester, layout: .board, rows: _tickets.sublist(0, 2));
    final counted = tester.widget<Text>(find.byKey(const Key('board rows')));
    expect(counted.data, '2 rows, 1 in several columns');
    await drag(tester, card('Export', 'Slow export'), column('Safari'));
    expect(held('t1'), ['customer', 'safari']);
    await drag(tester, card('Customer', 'Slow export'), column('Safari'));
    expect(held('t1'), ['safari']);
  });

  testWidgets('the column without a value refuses a card that has another', (
    tester,
  ) async {
    await show(
      tester,
      layout: .board,
      rows: [
        _tickets.first,
        _ticket('t2', 'Broken icon', ['customer']),
        _tickets.last,
      ],
    );
    final from = tester.getCenter(card('Export', 'Slow export'));
    final gesture = await tester.startGesture(from);
    await gesture.moveBy(const Offset(-20, 0));
    await tester.pump();
    await gesture.moveTo(tester.getCenter(column('No Labels')));
    await tester.pump();
    expectOne(find.text('It also has “Customer”'));
    await gesture.up();
    await tester.pumpAndSettle();
    expect(held('t1'), ['customer', 'export']);
    await drag(tester, card('Customer', 'Broken icon'), column('No Labels'));
    expect(held('t2'), isEmpty);
  });

  testWidgets('the editor opens in the line of a grouped row it was asked in', (
    tester,
  ) async {
    await show(tester);
    kit.retab((tab) => copiedTab(tab, group: (kit.id('labels'),)));
    await tester.pumpAndSettle();
    final line = cellOf('t1', 'name', under: 'export');
    await tap(tester, line);
    await key(tester, .enter);
    expectOne(inside(line, find.byKey(const Key('cell editor'))));
  });

  testWidgets('narrowing asks again for a new surplus row', (tester) async {
    await show(tester);
    await openLabels(tester);
    await tap(tester, find.text('One value'));
    await tap(tester, keyed('keep others'));
    kit.change(
      mutation(
        .setCell,
        block: view().block,
        row: kit.id('t2'),
        field: kit.id('labels'),
        cell: optionsValue([kit.id('export'), kit.id('safari')]),
      ),
    );
    await tap(tester, find.text('Keep one value'));
    expect(held('t2'), ['export', 'safari']);
    expectOne(inside(find.byType(Dialog), find.text('Broken icon')));
  });

  testWidgets('back to one value names the rows that have several and keeps '
      'the others in a text field', (tester) async {
    await show(tester);
    await openLabels(tester);
    await tap(tester, find.text('One value'));
    expect(kit.applied(.setFieldSeveral), isEmpty);
    final dialog = find.byType(Dialog);
    expectOne(inside(dialog, find.text('Slow export')));
    expectNone(inside(dialog, find.text('Broken icon')));
    expectOne(inside(dialog, find.textContaining('1 row has several labels')));
    await tap(tester, find.text('Keep one value'));
    final set = kit.applied(.setFieldSeveral).single;
    expect((set.on_, set.text), (false, 'More labels'));
    expectOne(kit.inTable(find.text('More labels')));
    expectOne(inside(cellOf('t1', 'labels'), find.byType(OptionTag)));
    await openLabels(tester);
    await tap(tester, find.text('Several values'));
    expect(kit.applied(.setFieldSeveral).last.on_, isTrue);
  });

  testWidgets('back to one value asks nothing when no row has several', (
    tester,
  ) async {
    await show(tester, rows: _tickets.sublist(1));
    await openLabels(tester);
    await tap(tester, find.text('One value'));
    expectNone(find.byType(Dialog));
    final set = kit.applied(.setFieldSeveral).single;
    expect((set.on_, set.text), (false, null));
  });

  testWidgets('a row whose linked rows are gone is told without one', (
    tester,
  ) async {
    await show(tester);
    const parent = BridgeField(
      id: 'parent',
      name: 'Parent',
      kind: .link,
      options: [],
      formula: '',
      several: true,
    );
    final table = view().block;
    final told = await kit.workspace.read(
      query(.surplus, block: table, field: kit.id('labels'), limit: 5),
    );
    await showAlone(
      tester,
      OneValueDialog(
        data: TableData(
          PageViews(kit.workspace, kit.page),
          table,
          database: const BridgeDatabase(name: 'Tickets', fields: [parent]),
          numbers: NumberFormat(),
          days: 'yyyy-MM-dd',
        ),
        field: parent,
        told: told,
      ),
    );
    expectOne(find.byKey(ValueKey('surplus ${kit.id('t1')}')));
  });
}
