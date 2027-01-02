import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/theme/icons.dart';
import 'package:liquid/src/workspace/table_tabs.dart' show copiedTab;

import 'core_kit.dart';
import 'focus_kit.dart';

void main() {
  final kit = CoreKit();

  Finder cellOf(String row, String field) =>
      kit.inTable(find.byKey(ValueKey('cell ${kit.id(row)} ${kit.id(field)}')));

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
            rowWith(id, {'name': cell(.text, text: name)}),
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

  testWidgets('a custom option reached by arrow is spoken once', (
    tester,
  ) async {
    await kit.show(tester, [TablePart(expenses)]);
    await tap(tester, cellOf('r1', 'category'));
    await key(tester, .enter);
    final heard = heardAnnouncements();
    await key(tester, .arrowDown);
    expect(heard, ['Home']);
    heard.clear();
    await key(tester, .enter);
    await tester.pump(const Duration(seconds: 1));
    expect(heard.single, allOf(contains('Home'), contains('Category')));
  });

  testWidgets('typing filters links and Enter and Tab return to the grid', (
    tester,
  ) async {
    await showHosts(tester);
    await tap(tester, cellOf('r1', 'host'));
    await tester.sendKeyEvent(.keyB, character: 'b');
    await tester.pumpAndSettle();
    final search = keyed('link search');
    expect(textIn(tester, search).controller.text, 'b');
    await key(tester, .enter);
    await tester.pumpAndSettle();
    expect(links(), ['bo']);
    expectNone(search);
    await key(tester, .enter);
    await tester.pumpAndSettle();
    expectOne(search);
    await key(tester, .tab);
    await tester.pumpAndSettle();
    expectNone(search);
    await tester.sendKeyEvent(.keyX, character: 'x');
    await tester.pumpAndSettle();
    expectOne(keyed('date picker'));
  });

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

  testWidgets('a single link keeps a newer choice until retry', (tester) async {
    await showHosts(tester, several: false);
    await tap(tester, cellOf('r1', 'host'));
    await tap(tester, cellOf('r1', 'host'));
    final gate = kit.core.gate = Completer<void>();
    await tap(tester, find.byKey(ValueKey('link choice ${kit.id('ana')}')));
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
    expect(links(), ['bo']);
    await letArrive(tester, gate);
    expect(links(), ['bo']);
    expect(await kit.workspace.mayClose(() {}), isFalse);
    await tap(tester, find.text('Try again'));
    expect(links(), ['ana']);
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
        kit.retab((tab) => copiedTab(tab, layout: .board));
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

  testWidgets('a picker sets the option it creates '
      'and moves on with ⇥', (tester) async {
    await kit.show(tester, [TablePart(expenses)]);
    final picker = find.byKey(const Key('select picker'));
    await tap(tester, cellOf('r1', 'category'));
    await key(tester, .enter);
    await typeInto(tester, inside(picker, find.byType(TextField)), 'Travel');
    await key(tester, .enter);
    expectOne(inside(cellOf('r1', 'category'), find.text('Travel')));

    await key(tester, .enter);
    await key(tester, .tab);
    await key(tester, .enter);
    expectNone(picker);
    await tester.enterText(
      kit.inTable(
        inside(find.byKey(const Key('cell editor')), find.byType(TextField)),
      ),
      '12',
    );
    await key(tester, .enter);
    final set = kit.applied(.setCell).last;
    expect(
      (kit.nameOf(set.row), kit.nameOf(set.field), set.cell!.number),
      ('r1', 'amount', 12.0),
    );
  });
}
