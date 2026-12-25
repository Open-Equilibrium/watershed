import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/shell.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/workspace/cell_values.dart';
import 'package:liquid/src/workspace/lookup.dart';
import 'package:liquid/src/workspace/table_data.dart';

import 'focus_kit.dart';
import 'core_kit.dart';

void main() {
  final kit = CoreKit();

  final menu = find.byKey(const Key('field menu'));
  Finder inMenu(Finder finder) => inside(menu, finder);
  Finder header(String name) => kit.inTable(find.text(name));
  final dialog = find.byType(Dialog);

  Finder chevron(String name) => find
      .descendant(
        of: find.ancestor(of: header(name), matching: find.byType(Row)).first,
        matching: find.byKey(const Key('column menu')),
      )
      .first;

  Future<void> open(WidgetTester tester, String name) =>
      tap(tester, chevron(name));

  Future<void> type(WidgetTester tester, String name) async {
    await typeInto(tester, inMenu(find.byType(TextField)), name);
  }

  List<(String?, String?)> renamed() => [
    for (final rename in kit.applied(.renameField))
      (kit.nameOf(rename.field), rename.text),
  ];

  testWidgets('an option is renamed and recoloured from the column menu', (
    tester,
  ) async {
    await kit.show(tester, [TablePart(expenses)]);
    await open(tester, 'Category');
    await tap(tester, inMenu(find.text('Options')));
    await tap(tester, inMenu(find.text('Home')));
    await tester.enterText(
      inMenu(find.byKey(const Key('option name'))),
      'House',
    );
    await tester.testTextInput.receiveAction(.done);
    await tester.pumpAndSettle();
    await tap(tester, inMenu(find.byKey(const Key('option color 3'))));
    expectOne(
      inside(find.byKey(Key('option ${kit.id('home')}')), find.text('House')),
    );
    final written = kit.applied(.setOption).last;
    expect(
      (
        kit.nameOf(written.field),
        kit.nameOf(written.option),
        written.text,
        written.color,
      ),
      ('category', 'home', 'House', 3),
    );
  });

  testWidgets(
    'Remove option clears the option from the column once confirmed',
    (tester) async {
      await kit.show(tester, [TablePart(expenses)]);
      Future<void> ask() async {
        await open(tester, 'Category');
        await tap(tester, inMenu(find.text('Options')));
        await tap(tester, inMenu(find.text('Home')));
        await tap(
          tester,
          inMenu(find.byKey(Key('option remove ${kit.id('home')}'))),
        );
        expectOne(find.text('Remove the option “Home”?'));
      }

      await ask();
      await tap(tester, find.text('Cancel'));
      expect(kit.applied(.removeOption), isEmpty);
      if (menu.evaluate().isNotEmpty) {
        await key(tester, .escape);
      }
      await ask();
      await key(tester, .enter);
      final removed = kit.applied(.removeOption).single;
      expect(
        (kit.nameOf(removed.field), kit.nameOf(removed.option)),
        ('category', 'home'),
      );
      expectNone(find.byKey(Key('option ${kit.id('home')}')));
    },
  );

  testWidgets('a column changes its type from the column menu to what its '
      'texts say in the language of the device', (tester) async {
    tester.platformDispatcher.localesTestValue = const [Locale('de', 'AT')];
    addTearDown(tester.platformDispatcher.clearLocalesTestValue);
    await kit.show(tester, [TablePart(expenses)], app: true);
    expect(
      Localizations.localeOf(tester.element(find.byType(AgentShell))),
      const Locale('de', 'AT'),
    );
    final table = kit.views.single.block;
    for (final (row, text) in ['1.234,5', '1.234'].indexed) {
      kit.change(
        mutation(
          .setCell,
          block: table,
          row: kit.id(expenses[row].id),
          field: kit.id('name'),
          cell: textValue(.text, text),
        ),
      );
    }
    await tester.pumpAndSettle();
    await open(tester, 'Name');
    await tap(tester, inMenu(find.byKey(const Key('field kind'))));
    await tap(tester, inMenu(find.byKey(const Key('kind number'))));
    final fields = kit.core.database(table).fields;
    expect(fields.byId(kit.id('name'))?.kind, BridgeFieldKind.number);
    final cells = [
      for (final row in kit.core.rowsOf(table)) cellOf(row, kit.id('name'))!,
    ];
    expect((cells[0].number, cells[1].number), (1234.5, 1234.0));
  });

  testWidgets('a number column takes a format from its menu', (tester) async {
    await kit.show(tester, [TablePart(expenses)]);
    await open(tester, 'Amount');
    await tap(tester, inMenu(find.byKey(const Key('field format'))));
    await tap(tester, inMenu(find.byKey(const Key('format percent'))));
    await tap(tester, inMenu(find.byKey(const Key('format decimals'))));
    await tap(tester, inMenu(find.byKey(const Key('format decimals'))));
    await tap(tester, inMenu(find.byKey(const Key('format thousands'))));
    final format = kit.applied(.setFieldFormat).last.format!;
    expect(
      (format.style, format.decimals, format.thousands),
      (BridgeNumberStyle.percent, 1, false),
    );
  });

  testWidgets('Delete field asks first; ⏎ deletes the field', (tester) async {
    await kit.show(tester, [TablePart(expenses)]);
    await open(tester, 'Category');
    await tap(tester, inMenu(find.text('Delete field…')));
    expectNone(menu);
    expectOne(find.text('Delete the field “Category”?'));
    expectOne(find.text('Its values in all 2 rows go with it.'));
    await tap(tester, find.text('Cancel'));
    expect(kit.applied(.removeField), isEmpty);
    await open(tester, 'Category');
    await tap(tester, inMenu(find.text('Delete field…')));
    await key(tester, .enter);
    expectNone(dialog);
    final removed = kit.applied(.removeField).single;
    expect(kit.nameOf(removed.field), 'category');
    expectNone(header('Category'));
  });

  testWidgets('⏎ renames, even with the pointer on Delete', (tester) async {
    await kit.show(tester, [TablePart(expenses)]);
    await open(tester, 'Category');
    final mouse = await tester.createGesture(kind: .mouse);
    await mouse.addPointer(
      location: tester.getCenter(inMenu(find.text('Delete field…'))),
    );
    addTearDown(mouse.removePointer);
    await tester.pumpAndSettle();
    await type(tester, 'Kind');
    await key(tester, .enter);
    expectNone(dialog);
    expect(renamed(), [('category', 'Kind')]);
  });
}
