import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/theme/icons.dart';

import 'fake_workspace.dart' show changedField;
import 'focus_kit.dart';
import 'core_kit.dart';

void main() {
  final kit = CoreKit();

  Finder cellOf(String row, String field) =>
      kit.inTable(find.byKey(ValueKey('cell ${kit.id(row)} ${kit.id(field)}')));
  final picker = find.byKey(const Key('select picker'));
  Finder inPicker(Finder finder) => inside(picker, finder);

  List<(String, String?)> chosen() => [
    for (final set in kit.applied(.setCell))
      (kit.nameOf(set.row)!, kit.nameOf(set.cell!.text)),
  ];

  List<BridgeRow> namedRows(int from, int to) => [
    for (var number = from; number <= to; number++) namedRow(number),
  ];

  Future<void> open(WidgetTester tester, String row) async {
    await tap(tester, cellOf(row, 'category'));
    await key(tester, .enter);
  }

  Future<void> showExpenses(
    WidgetTester tester, {
    int lastRow = 2,
    List<BridgeField> fields = expenseFields,
  }) => kit.show(tester, [
    TablePart([...expenses, ...namedRows(3, lastRow)], fields: fields),
  ]);

  testWidgets(
    'picking the option a cell holds writes nothing and warns of nothing',
    (tester) async {
      await showExpenses(tester);
      await open(tester, 'r1');
      await key(tester, .enter);
      expectNone(picker);
      expect(chosen(), isEmpty);
      expect(kit.workspace.problem.value, isNull);
    },
  );

  testWidgets('⏎ on a new name creates it in the next color', (tester) async {
    await showExpenses(tester);
    await open(tester, 'r1');
    await typeInto(tester, inPicker(find.byType(TextField)), 'Travel');
    expectOne(inPicker(find.text('Create')));
    await key(tester, .enter);
    final added = kit.applied(.addOption).single;
    expect(
      (kit.nameOf(added.field), added.text, added.color),
      ('category', 'Travel', 7),
    );
    final travel = kit.core
        .database(kit.views.single.block)
        .fields
        .firstWhere((field) => field.id == kit.id('category'))
        .options
        .last;
    expect(chosen(), [('r1', travel.id)]);
    expectOne(kit.inTable(find.text('Travel')));
  });

  testWidgets('keys typed before the options still filter', (tester) async {
    await showExpenses(tester);
    await tap(tester, cellOf('r1', 'category'));
    await tester.sendKeyEvent(.keyH);
    await key(tester, .keyO);
    expect(
      tester
          .widget<TextField>(inPicker(find.byType(TextField)))
          .controller!
          .text,
      'ho',
    );
  });

  testWidgets('⇥ in the options keeps the value, selects next', (tester) async {
    await showExpenses(tester);
    await open(tester, 'r1');
    await key(tester, .tab);
    expectNone(picker);
    await key(tester, .enter);
    await tester.enterText(
      kit.inTable(
        inside(find.byKey(const Key('cell editor')), find.byType(TextField)),
      ),
      '12',
    );
    await key(tester, .enter);
    expect(
      [
        for (final set in kit.applied(.setCell))
          (kit.nameOf(set.row), kit.nameOf(set.field), set.cell!.number),
      ],
      [('r1', 'amount', 12.0)],
    );
  });

  const host = BridgeField(
    id: 'host',
    name: 'Host',
    kind: .link,
    options: [],
    formula: '',
    link: 'people',
    several: true,
  );

  Future<void> showHosts(WidgetTester tester, {bool several = true}) async {
    await kit.show(tester, [
      TablePart(
        [
          for (final (id, name) in [('ana', 'Ana'), ('bo', 'Bo')])
            BridgeRow(
              id: id,
              cells: [
                BridgeFieldCell(
                  field: 'name',
                  value: cell(.text, text: name),
                ),
              ],
              computed: const [],
            ),
        ],
        fields: [expenseFields.first],
        name: 'People',
        hidden: 'people',
      ),
      TablePart(
        expenses,
        fields: [
          expenseFields.first,
          changedField(host, several: several),
          ...expenseFields.skip(1),
        ],
      ),
    ]);
  }

  List<String> links() => [
    for (final row in kit.core.rowsOf(kit.views.single.block))
      for (final held in row.cells)
        if (row.id == kit.id('r1') && held.field == kit.id('host'))
          for (final link in held.value.links) kit.nameOf(link.id)!,
  ];

  testWidgets('a second tap on a link cell opens its table\'s rows, and a row '
      'chosen links the cell', (tester) async {
    await showHosts(tester);
    await tap(tester, cellOf('r1', 'host'));
    expectNone(find.byKey(ValueKey('link choice ${kit.id('ana')}')));

    await tap(tester, cellOf('r1', 'host'));
    await tap(tester, find.byKey(ValueKey('link choice ${kit.id('ana')}')));

    final set = kit.applied(.linkRow).single;
    expect(
      (kit.nameOf(set.row), kit.nameOf(set.link), set.on_),
      ('r1', 'ana', true),
    );
    expectOne(inside(cellOf('r1', 'host'), find.text('Ana')));
  });

  testWidgets('a link field of one row replaces its row and closes the list', (
    tester,
  ) async {
    await showHosts(tester, several: false);
    for (final id in ['ana', 'bo']) {
      await tap(tester, cellOf('r1', 'host'));
      final choice = find.byKey(ValueKey('link choice ${kit.id(id)}'));
      if (choice.evaluate().isEmpty) {
        await tap(tester, cellOf('r1', 'host'));
      }
      await tap(tester, choice);
      expectNone(choice);
      expect(links(), [id]);
    }
  });

  for (final board in [true, false]) {
    testWidgets('a refused link stays out of the next one in '
        '${board ? 'a card’s popover' : 'the Table'}', (tester) async {
      await showHosts(tester);
      if (board) {
        final view = kit.views.single;
        await kit.workspace.apply(
          mutation(
            .setTabLayout,
            page: kit.page,
            view: view.id,
            tab: view.tabs.first.id,
            layout: .board,
          ),
        );
        await tester.pumpAndSettle();
        await tap(tester, find.text('Groceries'));
        await tap(tester, find.byKey(Key('pick ${kit.id('host')}')));
      } else {
        await tap(tester, cellOf('r1', 'host'));
        await tap(tester, cellOf('r1', 'host'));
      }
      Finder choice(String id) =>
          find.byKey(ValueKey('link choice ${kit.id(id)}'));
      bool checked(String id) => inside(
        choice(id),
        find.byIcon(LucideIcons.check),
      ).evaluate().isNotEmpty;

      kit.core.refuseNext = 1;
      await tap(tester, choice('ana'));
      expect(checked('ana'), isFalse);
      await tap(tester, choice('bo'));
      expect((checked('ana'), checked('bo')), (false, true));
      expect(links(), ['bo']);
      kit.core.gate = Completer();
      await tap(tester, choice('ana'));
      await tap(tester, choice('bo'));
      kit.core.gate!.complete();
      kit.core.gate = null;
      await tester.pumpAndSettle();
      expect(links(), ['ana']);
    });
  }

  testWidgets('a link chosen from an older row keeps one added elsewhere', (
    tester,
  ) async {
    await showHosts(tester);
    await tap(tester, cellOf('r1', 'host'));
    await tap(tester, cellOf('r1', 'host'));
    kit.change(
      mutation(
        .linkRow,
        block: kit.views.single.block,
        row: kit.id('r1'),
        field: kit.id('host'),
        link: kit.id('bo'),
        on: true,
      ),
    );

    await tap(tester, find.byKey(ValueKey('link choice ${kit.id('ana')}')));
    expect(links(), ['bo', 'ana']);
  });
}
