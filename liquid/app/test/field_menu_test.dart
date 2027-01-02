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

  final gross = TablePart(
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
  );
  testWidgets(
    'a finger hold on the Table header opens the field menu',
    variant: TargetPlatformVariant.only(.linux),
    (tester) async {
      await kit.show(tester, [gross]);
      await tester.longPress(header('Gross'));
      await tester.pumpAndSettle();
      expectOne(menu);
    },
  );

  for (final reopen in [false, true]) {
    testWidgets(
      'a held field formula keeps a newer expression, reopen=$reopen',
      (tester) async {
        await kit.show(tester, [gross]);
        await open(tester, 'Gross');
        await tester.enterText(inMenu(find.byType(TextField)).last, '=2+3');
        final gate = kit.core.gate = Completer<void>();
        await key(tester, .enter);
        void other(String value) => kit.change(
          mutation(
            .setFieldFormula,
            block: kit.blockAt(0),
            field: kit.id('gross'),
            text: value,
          ),
        );
        other('6*7');
        await letArrive(tester, gate);
        expect(kit.core.database(kit.blockAt(0)).fields.last.formula, '6*7');
        expect(await kit.workspace.mayClose(() {}), isFalse);
        if (reopen) {
          await tester.tapAt(const Offset(600, 180));
          await tester.pumpAndSettle();
          other('8*9');
          await tester.pumpAndSettle();
          await open(tester, 'Gross');
          await key(tester, .enter);
          expect(kit.core.database(kit.blockAt(0)).fields.last.formula, '8*9');
          expect(await kit.workspace.mayClose(() {}), isFalse);
        }
        await key(tester, .enter);
        expect(kit.core.database(kit.blockAt(0)).fields.last.formula, '2+3');
        expect(await kit.workspace.mayClose(() {}), isTrue);
      },
    );
  }

  for (final leave in ['click', 'quit', 'enter']) {
    testWidgets('second formula after Enter then $leave', (tester) async {
      await kit.show(tester, [gross]);
      await open(tester, 'Gross');
      final editor = inMenu(find.byType(TextField)).last;
      String stored() => kit.core.database(kit.blockAt(0)).fields.last.formula;
      await tester.enterText(editor, '=2+3');
      await key(tester, .enter);
      expect(stored(), '2+3');
      await tester.enterText(editor, '=4+5');
      await tester.pumpAndSettle();
      if (leave == 'click') {
        await tester.tapAt(const Offset(600, 180));
        await tester.pumpAndSettle();
        expectNone(menu);
      }
      if (leave == 'enter') await key(tester, .enter);
      final closed = await kit.workspace.mayClose(() {});
      await tester.pumpAndSettle();
      expect((stored(), closed), ('4+5', true));
    });
  }
  for (final conflict in [true, false]) {
    testWidgets('copied fields keep separate drafts, conflict=$conflict', (
      tester,
    ) async {
      await kit.show(tester, [gross, gross]);
      final tables = kit.views.map((v) => v.block).toList();
      expect(tables.toSet().length, 2);
      expect(
        kit.core.database(tables.last).fields.last.id,
        kit.core.database(tables.first).fields.last.id,
      );
      Finder arrow(int i) => inside(
        find
            .ancestor(of: header('Gross').at(i), matching: find.byType(Row))
            .first,
        find.byKey(const Key('column menu')),
      ).first;
      await tap(tester, arrow(0));
      await tester.enterText(inMenu(find.byType(TextField)).last, '=2+3');
      final gate = kit.core.gate = Completer<void>();
      if (!conflict) kit.core.refuseNext = 1;
      await key(tester, .enter);
      if (conflict) {
        kit.change(
          mutation(
            .setFieldFormula,
            block: tables.first,
            field: kit.id('gross'),
            text: '6*7',
          ),
        );
      }
      await letArrive(tester, gate);
      expect(
        kit.core.database(tables.first).fields.last.formula,
        conflict ? '6*7' : '1+2',
      );
      await tester.tapAt(const Offset(600, 180));
      await tester.pumpAndSettle();
      expectNone(menu);
      await tap(tester, arrow(1));
      final shown = tester
          .widget<TextField>(inMenu(find.byType(TextField)).last)
          .controller!
          .text;
      await key(tester, .enter);
      expect(
        (
          shown,
          kit.core.database(tables.last).fields.last.formula,
          await kit.workspace.mayClose(() {}),
        ),
        ('=1+2', '1+2', false),
      );
    });
  }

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
          await tester.sendKeyEvent(.arrowDown);
          await key(tester, .enter);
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
