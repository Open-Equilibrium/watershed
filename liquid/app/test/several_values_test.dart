import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:intl/intl.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/theme/theme.dart';
import 'package:liquid/src/workspace/page_views.dart';
import 'package:liquid/src/workspace/cell_values.dart';
import 'package:liquid/src/workspace/several_values.dart';
import 'package:liquid/src/workspace/table_cells.dart';
import 'package:liquid/src/workspace/table_data.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'focus_kit.dart';
import 'core_kit.dart';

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

BridgeRow _ticket(String id, String name, List<String> labels) => BridgeRow(
  id: id,
  cells: [
    BridgeFieldCell(
      field: 'name',
      value: cell(.text, text: name),
    ),
    if (labels.isNotEmpty)
      BridgeFieldCell(field: 'labels', value: optionsValue(labels)),
  ],
  computed: const [],
);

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
    BridgeField labels = _labels,
    List<BridgeRow>? rows,
  }) async {
    await kit.show(tester, [
      TablePart(rows ?? _tickets, fields: [expenseFields.first, labels]),
    ]);
    if (layout == .table) return;
    await kit.workspace.apply(
      mutation(
        .setTabLayout,
        page: kit.page,
        view: view().id,
        tab: view().tabs.first.id,
        layout: layout,
      ),
    );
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
      find
          .ancestor(
            of: inside(
              find.byKey(const Key('table columns')),
              find.text('Labels'),
            ),
            matching: find.byType(Row),
          )
          .first,
      find.byKey(const Key('column menu')),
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
    await key(tester, .enter);
    await key(tester, .backspace);
    expect(held('t1'), ['customer']);
    expectOne(picker);
  });

  testWidgets('a new value typed into the picker joins the others', (
    tester,
  ) async {
    await show(tester);
    await tap(tester, cellOf('t2', 'labels'));
    await key(tester, .enter);
    await typeInto(tester, inPicker(find.byType(TextField)), 'Billing');
    await key(tester, .enter);
    expect(held('t2'), hasLength(2));
    expectOne(inside(cellOf('t2', 'labels'), find.text('Billing')));
    expectOne(picker);
  });

  testWidgets('a Board shows a card in each of its columns and counts the row '
      'once', (tester) async {
    await show(tester, layout: .board);
    expectOne(card('Customer', 'Slow export'));
    expectOne(card('Export', 'Slow export'));
    expect(
      tester.widget<Text>(find.byKey(const Key('board rows'))).data,
      '3 rows, 1 in several columns',
    );
  });

  testWidgets('a card dragged to another column changes the value it came from '
      'and keeps the others', (tester) async {
    await show(tester, layout: .board, rows: _tickets.sublist(0, 2));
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

  testWidgets('a card names its other columns on hover and opens where it was '
      'tapped', (tester) async {
    await show(tester, layout: .board);
    expectOne(
      find.descendant(
        of: card('Export', 'Slow export'),
        matching: find.byTooltip('Also in Customer'),
      ),
    );
    await tap(tester, card('Export', 'Slow export'));
    expectOne(find.byKey(const Key('row popover')));
  });

  testWidgets(
    'a grouped Table shows a row under each value, and its edits stay '
    'in the line they were made in',
    (tester) async {
      await show(tester);
      await kit.workspace.apply(
        mutation(
          .setTabGroup,
          page: kit.page,
          view: view().id,
          tab: view().tabs.first.id,
          field: kit.id('labels'),
        ),
      );
      await tester.pumpAndSettle();
      expectOne(cellOf('t1', 'name', under: 'customer'));
      await tap(tester, cellOf('t1', 'name', under: 'export'));
      await key(tester, .enter);
      expectOne(
        inside(
          cellOf('t1', 'name', under: 'export'),
          find.byKey(const Key('cell editor')),
        ),
      );
    },
  );

  testWidgets('a filter asks for any, all or none of several values', (
    tester,
  ) async {
    await show(tester);
    final menu = find.byKey(const Key('table query menu'));
    await tap(tester, find.byKey(const Key('table filter')));
    await tap(tester, inside(menu, find.text('Add a filter')));
    await tap(tester, find.byKey(const Key('filter field')));
    await tap(tester, inside(menu, find.text('Labels')));
    await tap(tester, inside(menu, find.text('Customer')));
    await tap(tester, inside(menu, find.text('Safari')));
    final any = view().tabs.first.filters.single;
    expect(any.matches, BridgeMatch.anyOf);
    expect(any.value!.options.map(kit.nameOf), ['customer', 'safari']);
    expect(cellOf('t3', 'name'), findsNothing);
    expectOne(find.text('Labels contains any of Customer, Safari'));
    for (final option in ['customer', 'safari']) {
      await kit.workspace.apply(
        mutation(
          .removeOption,
          block: view().block,
          field: kit.id('labels'),
          option: kit.id(option),
        ),
      );
    }
    await tester.pumpAndSettle();
    expectOne(
      find.text('Labels contains any of a removed option, a removed option'),
    );
  });

  testWidgets('a field starts to hold several values without a question', (
    tester,
  ) async {
    await show(
      tester,
      labels: BridgeField(
        id: _labels.id,
        name: _labels.name,
        kind: _labels.kind,
        options: _labels.options,
        formula: '',
      ),
      rows: [_tickets.last],
    );
    await openLabels(tester);
    await tap(tester, find.text('Several values'));
    final set = kit.applied(.setFieldSeveral).single;
    expect((kit.nameOf(set.field), set.on_, set.text), ('labels', true, null));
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
    expect(
      inside(dialog, find.textContaining('1 row has several labels')),
      findsOneWidget,
    );
    await tap(tester, find.text('Keep one value'));
    final set = kit.applied(.setFieldSeveral).single;
    expect((set.on_, set.text), (false, 'More labels'));
    expectOne(kit.inTable(find.text('More labels')));
    expectOne(inside(cellOf('t1', 'labels'), find.byType(OptionTag)));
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
    await tester.pumpWidget(
      MaterialApp(
        theme: liquidTheme(.light),
        home: OneValueDialog(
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
      ),
    );
    expectOne(find.byKey(ValueKey('surplus ${kit.id('t1')}')));
    expect(tester.takeException(), isNull);
  });
}
