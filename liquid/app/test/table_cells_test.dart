import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/workspace/row_fields.dart';

import 'focus_kit.dart';
import 'core_kit.dart';

void main() {
  final kit = CoreKit(statusBar: true);

  Finder cellOf(String row, String field) =>
      kit.inTable(find.byKey(ValueKey('cell ${kit.id(row)} ${kit.id(field)}')));

  Finder editor() => kit.inTable(
    inside(find.byKey(const Key('cell editor')), find.byType(TextField)),
  );

  List<(String, String, BridgeCell)> written() => [
    for (final set in kit.applied(.setCell))
      (kit.nameOf(set.row)!, kit.nameOf(set.field)!, set.cell!),
  ];

  BridgeCell text(String text) => cell(.text, text: text);

  Future<void> startEdit(WidgetTester tester, String row, String field) async {
    await tap(tester, cellOf(row, field));
    await key(tester, .enter);
  }

  testWidgets('the arrows and ⇥ move the selection', (tester) async {
    await kit.show(tester, [TablePart(expenses)]);
    await tap(tester, cellOf('r1', 'name'));
    await key(tester, .arrowRight);
    await key(tester, .delete);
    await key(tester, .arrowDown);
    await key(tester, .delete);
    await tester.sendKeyDownEvent(.shift);
    await key(tester, .tab);
    await tester.sendKeyUpEvent(.shift);
    await key(tester, .delete);
    await tap(tester, cellOf('r1', 'amount'));
    await key(tester, .arrowRight);
    await key(tester, .tab);
    expect(written().map((write) => (write.$1, write.$2)), [
      ('r1', 'date'),
      ('r2', 'date'),
      ('r2', 'name'),
    ]);
    await key(tester, .enter);
    expectOne(inside(cellOf('r2', 'name'), editor()));
  });

  testWidgets('a checkbox ticks on a click and on Space', (tester) async {
    await kit.show(tester, [TablePart(expenses)]);
    await tap(tester, cellOf('r2', 'paid'));
    await key(tester, .space);
    expect(written().map((write) => write.$3.checked), [true, false]);
  });

  testWidgets('keys typed before the editor still count', (tester) async {
    await kit.show(tester, [TablePart(expenses)]);
    await tap(tester, cellOf('r1', 'name'));
    await tester.sendKeyEvent(.keyA);
    await key(tester, .keyB);
    expect(tester.widget<TextField>(editor()).controller!.text, 'ab');
  });

  testWidgets('an edit of a removed row ends with a notice', (tester) async {
    await kit.show(tester, [
      TablePart([...expenses, namedRow(3)]),
    ]);
    final table = kit.views.single.block;
    await startEdit(tester, 'r2', 'name');
    await tester.enterText(editor(), 'Power');
    kit.change(mutation(.removeRow, block: table, row: kit.id('r2')));
    await tester.pumpAndSettle();
    expectNone(editor());
    expectOne(kit.inTable(find.text('Row 3')));
    expect(written(), [('r2', 'name', text('Power'))]);
    expectOne(find.textContaining('Liquid did not save this change'));
  });

  testWidgets('a number that is none says so on leaving', (tester) async {
    await kit.show(tester, [TablePart(expenses)]);
    await startEdit(tester, 'r1', 'amount');
    await tester.enterText(editor(), '12x');
    kit.workspace.newPage(kit.workspace.open.value!.area);
    await tester.pumpAndSettle();
    expect(written(), isEmpty);
    expectOne(find.textContaining('“12x” is no number'));
  });

  testWidgets('a number that is none says so once on the Page of its row', (
    tester,
  ) async {
    await kit.show(tester, [TablePart(expenses)]);
    final told = <String>[];
    kit.workspace.notify = (_, text, {undo, open, openLabel}) => told.add(text);
    await kit.workspace.openRow(kit.views.single.block, kit.id('r1'));
    await tester.pumpAndSettle();
    final amount = inside(
      find.byType(RowFields),
      find.byWidgetPredicate(
        (field) => field is TextField && field.controller?.text == '84.2',
      ),
    );
    await tester.showKeyboard(amount);
    tester.testTextInput.enterText('12x');
    await tester.testTextInput.receiveAction(.done);
    primaryFocus!.unfocus();
    await tester.pumpAndSettle();
    expect(told, ['“12x” is no number.']);
    expect(written(), isEmpty);
  });

  testWidgets('every number field of a row says that its entry is no number', (
    tester,
  ) async {
    await kit.show(tester, [
      TablePart(
        expenses,
        fields: [
          ...expenseFields,
          const BridgeField(
            id: 'tax',
            name: 'Tax',
            kind: .number,
            options: [],
            formula: '',
          ),
        ],
      ),
    ]);
    final told = <String>[];
    kit.workspace.notify = (_, text, {undo, open, openLabel}) => told.add(text);
    await kit.workspace.openRow(kit.views.single.block, kit.id('r1'));
    await tester.pumpAndSettle();
    final fields = inside(find.byType(RowFields), find.byType(TextField));
    final amount = fields.at(fields.evaluate().length - 2);
    for (final field in [amount, fields.last, amount]) {
      await tester.enterText(field, 'n/a');
      primaryFocus!.unfocus();
      await tester.pumpAndSettle();
    }
    expect(told, List.filled(3, '“n/a” is no number.'));
  });

  group('date picker', () {
    final picker = find.byKey(const Key('date picker'));
    Finder inPicker(Finder finder) => inside(picker, finder);
    String typed(WidgetTester tester) => tester
        .widget<TextField>(inPicker(find.byType(TextField)))
        .controller!
        .text;

    Future<void> type(WidgetTester tester, String text) async {
      await typeInto(tester, inPicker(find.byType(TextField)), text);
    }

    List<(String, String?)> written() => [
      for (final set in kit.applied(.setCell))
        (
          kit.nameOf(set.row)!,
          set.cell!.kind == .date ? kit.nameOf(set.cell!.text) : null,
        ),
    ];

    Future<void> open(WidgetTester tester, String row) async {
      await tap(tester, cellOf(row, 'date'));
      await key(tester, .enter);
    }

    testWidgets('typing and esc write nothing; Clear empties', (tester) async {
      await kit.show(tester, [TablePart(expenses)]);
      await open(tester, 'r1');
      await type(tester, '2026-10-15');
      await key(tester, .escape);
      expectNone(picker);
      expect(written(), isEmpty);

      await key(tester, .enter);
      await tap(tester, inPicker(find.text('Clear')));
      expectNone(picker);
      final set = kit.applied(.setCell).single;
      expect(
        (kit.nameOf(set.row), kit.nameOf(set.field), set.cell!.kind),
        ('r1', 'date', BridgeCellKind.empty),
      );

      await tap(tester, cellOf('r2', 'date'));
      await key(tester, .digit1);
      expectOne(picker);
      expect(typed(tester), '1');
    });

    testWidgets('⇥ writes the day typed and moves on', (tester) async {
      await kit.show(tester, [TablePart(expenses)]);
      await open(tester, 'r1');
      await key(tester, .arrowDown);
      await key(tester, .tab);
      expectNone(picker);
      expect(written(), [('r1', '2026-11-02')]);
      await key(tester, .enter);
      expectOne(find.byKey(const Key('select picker')));
    });

    testWidgets('a click outside writes a day, drops a non-day', (
      tester,
    ) async {
      await kit.show(tester, [TablePart(expenses)]);
      await open(tester, 'r1');
      await type(tester, '2026-10-15');
      await tester.tapAt(const Offset(1300, 850));
      await tester.pumpAndSettle();
      expectNone(picker);
      expect(written(), [('r1', '2026-10-15')]);
      await open(tester, 'r2');
      await type(tester, 'soon');
      await tester.tapAt(const Offset(1300, 850));
      await tester.pumpAndSettle();
      expectNone(picker);
      expectNone(kit.inTable(find.text('“soon” is no date.')));
      expect(written(), [('r1', '2026-10-15')]);
    });

    for (final form in ['10/15/26', '1/1/12345', '1/1/999999']) {
      testWidgets('a year not of 4 digits is no date', (tester) async {
        await kit.show(tester, [TablePart(expenses)]);
        await open(tester, 'r1');
        await type(tester, form);
        await key(tester, .enter);
        expectOne(picker);
        expectOne(kit.inTable(find.text('“$form” is no date.')));
        expect(written(), isEmpty);
      });
    }
  });
}
