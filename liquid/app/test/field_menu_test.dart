import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/shell.dart';
import 'package:liquid/src/rust/api/database.dart' show BridgeField;
import 'package:liquid/src/rust/third_party/liquid_core.dart';
import 'package:liquid/src/workspace/cell_values.dart';
import 'package:liquid/src/workspace/lookup.dart';
import 'package:liquid/src/workspace/table_data.dart';

import 'package:liquid/src/workspace/language_picker.dart';

import 'core_kit.dart';
import 'focus_kit.dart';

void main() {
  final kit = CoreKit();

  final menu = find.byKey(const Key('field menu'));
  Finder inMenu(Finder finder) => inside(menu, finder);
  Finder header(String name) => kit.inTable(find.text(name));
  final dialog = find.byType(Dialog);

  Finder chevron(String name) => inside(
    find.ancestor(of: header(name), matching: find.byType(Row)).first,
    find.byKey(const Key('column menu')),
  ).first;

  Future<void> open(WidgetTester tester, String name) =>
      tap(tester, chevron(name));

  Future<void> type(WidgetTester tester, String name) async {
    await typeInto(tester, inMenu(find.byType(TextField)), name);
  }

  List<(String?, String?)> renamed() => [
    for (final rename in kit.applied(.renameField))
      (kit.nameOf(rename.field), rename.text),
  ];

  testWidgets('a held field formula keeps a newer expression', (tester) async {
    await kit.show(tester, [
      TablePart(
        [],
        fields: [
          expenseFields.first,
          const BridgeField(
            id: 'gross',
            name: 'Gross',
            kind: .formula,
            options: [],
            formula: '1+2',
          ),
        ],
      ),
    ]);
    await open(tester, 'Gross');
    await tester.enterText(inMenu(find.byType(TextField)).last, '=2+3');
    final gate = kit.core.gate = Completer<void>();
    await key(tester, .enter);
    kit.change(
      mutation(
        .setFieldFormula,
        block: kit.blockAt(0),
        field: kit.id('gross'),
        text: '6*7',
      ),
    );
    await letArrive(tester, gate);
    expect(kit.core.database(kit.blockAt(0)).fields.last.formula, '6*7');
  });

  testWidgets('Options adds the first Select option', (tester) async {
    await kit.show(tester, [
      TablePart(
        [],
        fields: [
          expenseFields.first,
          const BridgeField(
            id: 'status',
            name: 'Status',
            kind: .select,
            options: [],
            formula: '',
          ),
        ],
      ),
    ]);
    await open(tester, 'Status');
    await tap(tester, keyed('field options'));
    tester.testTextInput.enterText('Open');
    await key(tester, .enter);
    expect(
      kit.core.database(kit.blockAt(0)).fields.last.options.single.name,
      'Open',
    );
  });

  testWidgets('Tab and Enter open code languages', (tester) async {
    await pumpApp(
      tester,
      Scaffold(
        body: LanguagePicker(
          language: 'dart',
          onChosen: (_) {},
          returnTo: () => null,
        ),
      ),
    );
    await key(tester, .tab);
    await key(tester, .enter);
    expectOne(find.byKey(const Key('language search')));
  });

  testWidgets('Escape closes the menu after renaming and removing an option', (
    tester,
  ) async {
    await kit.show(tester, [TablePart(expenses)]);
    await open(tester, 'Category');
    await tap(tester, inMenu(find.text('Options')));
    await tap(tester, inMenu(find.text('Home')));
    await tester.enterText(keyed('option name'), 'House');
    await pressDone(tester);
    await tap(tester, inMenu(keyed('option remove ${kit.id('home')}')));
    await tap(tester, find.text('Remove option'));
    expectNone(keyed('option ${kit.id('home')}'));
    expectOne(menu);
    await key(tester, .escape);
    expectNone(menu);
  });

  testWidgets('Escape still works after collapsing the option editor', (
    tester,
  ) async {
    await kit.show(tester, [TablePart(expenses)]);
    await open(tester, 'Category');
    for (final item in ['Options', 'Home', 'Options']) {
      await tap(tester, inMenu(find.text(item)));
    }
    await key(tester, .escape);
    expectNone(menu);
  });

  for (final option in [false, true]) {
    final target = option ? 'option' : 'field';
    testWidgets('Escape leaves $target composition to the input method', (
      tester,
    ) async {
      await kit.show(tester, [TablePart(expenses)]);
      await open(tester, 'Category');
      if (option) {
        await tap(tester, inMenu(find.text('Options')));
        await tap(tester, inMenu(find.text('Home')));
      }
      final name = option
          ? keyed('option name')
          : inMenu(find.byType(TextField));
      expect(tester.widget<TextField>(name).focusNode!.hasPrimaryFocus, isTrue);
      await tester.showKeyboard(name);
      tester.testTextInput.updateEditingValue(
        const TextEditingValue(
          text: 'House',
          selection: TextSelection.collapsed(offset: 5),
          composing: TextRange(start: 0, end: 5),
        ),
      );
      await tester.pump();
      final value = tester.widget<TextField>(name).controller!.value;
      expect(value.composing.isCollapsed, isFalse);
      await key(tester, .escape);
      expect(kit.applied(.setOption), isEmpty);
      expect(renamed(), isEmpty);
      expectOne(menu);
    });
  }

  for (final escape in [true, false]) {
    testWidgets(
      escape
          ? 'Escape discards the option name'
          : 'arrows open options and clicking out saves the rename',
      (tester) async {
        await kit.show(tester, [TablePart(expenses)]);
        await open(tester, 'Category');
        await pressKeys(tester, [.arrowDown, .arrowDown, .enter]);
        if (escape) {
          await pressKeys(tester, [.arrowDown, .enter]);
        } else {
          await tap(tester, inMenu(find.text('Home')));
        }
        await tester.enterText(find.byKey(const Key('option name')), 'House');
        if (escape) {
          await key(tester, .escape);
        } else {
          await tester.tapAt(const Offset(5, 5));
          await tester.pumpAndSettle();
        }
        expectNone(menu);
        expect(kit.applied(.setOption).map((edit) => edit.text), [
          if (!escape) 'House',
        ]);
      },
    );
  }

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
    expect(fields.byId(kit.id('name'))?.kind, FieldKind.number);
    final cells = [
      for (final row in kit.core.rowsOf(table)) cellOf(row, kit.id('name'))!,
    ];
    expect((cells[0].number, cells[1].number), (1234.5, 1234.0));
  });

  for (final option in [true, false]) {
    testWidgets('a stale removal keeps new field values (option $option)', (
      tester,
    ) async {
      await kit.show(tester, [TablePart(expenses)]);
      await open(tester, 'Category');
      if (option) {
        await tap(tester, inMenu(find.text('Options')));
        await tap(tester, inMenu(find.text('Home')));
        await tap(
          tester,
          inMenu(find.byKey(Key('option remove ${kit.id('home')}'))),
        );
      } else {
        await tap(tester, inMenu(find.text('Delete field…')));
      }
      final table = kit.views.single.block;
      void addValue() {
        final added = kit
            .change(mutation(.addRow, block: table, last: true))
            .row!;
        kit.change(
          mutation(
            .setCell,
            block: table,
            row: added,
            field: kit.id('category'),
            cell: textValue(.select, kit.id('home')),
          ),
        );
      }

      addValue();
      await key(tester, .enter);
      final row = kit.core.rowsOf(table).last;
      expect(cellOf(row, kit.id('category'))?.text, kit.id('home'));
      expectOne(dialog);
      addValue();
      await tap(tester, find.text(option ? 'Remove anyway' : 'Delete anyway'));
      expectNone(dialog);
      expect(
        cellOf(kit.core.rowsOf(table).last, kit.id('category'))?.text,
        isNull,
      );
    });
  }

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

  testWidgets('a swatch recolours the option opened in the column menu', (
    tester,
  ) async {
    await kit.show(tester, [TablePart(expenses)]);
    await open(tester, 'Category');
    await tap(tester, inMenu(find.text('Options')));
    await tap(tester, inMenu(find.text('Home')));
    await tester.enterText(find.byKey(const Key('option name')), '  ');
    await tap(tester, inMenu(find.byKey(const Key('option color 3'))));
    final written = kit.applied(.setOption).last;
    expect((kit.nameOf(written.option), written.color), ('home', 3));
    expect(written.text, 'Home');
  });
}
