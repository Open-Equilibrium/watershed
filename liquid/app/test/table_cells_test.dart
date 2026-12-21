import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/rust/api/workspace.dart';

import 'focus_kit.dart';
import 'page_kit.dart';

void main() {
  final kit = PageKit(statusBar: true);

  Finder cellOf(String row, String field) =>
      kit.inTable(find.byKey(ValueKey('cell $row $field')));

  Finder editor() => kit.inTable(
    find.descendant(
      of: find.byKey(const Key('cell editor')),
      matching: find.byType(TextField),
    ),
  );

  List<(String, String, BridgeCell)> written() => [
    for (final set in kit.applied(BridgeMutationKind.setCell))
      (set.row!, set.field!, set.cell!),
  ];

  BridgeCell text(String text) => cell(BridgeCellKind.text, text: text);

  Future<void> startEdit(WidgetTester tester, String row, String field) async {
    await tap(tester, cellOf(row, field));
    await key(tester, LogicalKeyboardKey.enter);
  }

  testWidgets('the arrows and ⇥ move the selection', (tester) async {
    await kit.show(tester, [TablePart(expenses)]);
    await tap(tester, cellOf('r1', 'name'));
    await key(tester, LogicalKeyboardKey.arrowRight);
    await key(tester, LogicalKeyboardKey.delete);
    await key(tester, LogicalKeyboardKey.arrowDown);
    await key(tester, LogicalKeyboardKey.delete);
    await tester.sendKeyDownEvent(LogicalKeyboardKey.shift);
    await key(tester, LogicalKeyboardKey.tab);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.shift);
    await key(tester, LogicalKeyboardKey.delete);
    await tap(tester, cellOf('r1', 'amount'));
    await key(tester, LogicalKeyboardKey.arrowRight);
    await key(tester, LogicalKeyboardKey.tab);
    expect(written().map((write) => (write.$1, write.$2)), [
      ('r1', 'date'),
      ('r2', 'date'),
      ('r2', 'name'),
    ]);
    await key(tester, LogicalKeyboardKey.enter);
    expect(
      find.descendant(of: cellOf('r2', 'name'), matching: editor()),
      findsOneWidget,
    );
  });

  testWidgets('a checkbox ticks on a click and on Space', (tester) async {
    await kit.show(tester, [TablePart(expenses)]);
    await tap(tester, cellOf('r2', 'paid'));
    await key(tester, LogicalKeyboardKey.space);
    expect(written().map((write) => write.$3.checked), [true, false]);
  });

  testWidgets('keys typed before the editor still count', (tester) async {
    await kit.show(tester, [TablePart(expenses)]);
    await tap(tester, cellOf('r1', 'name'));
    await tester.sendKeyEvent(LogicalKeyboardKey.keyA);
    await tester.sendKeyEvent(LogicalKeyboardKey.keyB);
    await tester.pumpAndSettle();
    expect(tester.widget<TextField>(editor()).controller!.text, 'ab');
  });

  testWidgets('an edit of a removed row ends with a notice', (tester) async {
    await kit.show(tester, [
      TablePart([...expenses, namedRow(3)]),
    ]);
    final table = kit.fake.views[kit.page]!.single.block;
    await startEdit(tester, 'r2', 'name');
    await tester.enterText(editor(), 'Power');
    final rows = kit.fake.rows[table]!;
    kit.fake.putRows(kit.page, table, [rows[0], rows[2]]);
    await tester.pumpAndSettle();
    expect(editor(), findsNothing);
    expect(kit.inTable(find.text('Row 3')), findsOneWidget);
    expect(written(), [('r2', 'name', text('Power'))]);
    expectOne(find.textContaining('Liquid did not save this change'));
  });

  testWidgets('a number that is none says so on leaving', (tester) async {
    await kit.show(tester, [TablePart(expenses)]);
    await startEdit(tester, 'r1', 'amount');
    await tester.enterText(editor(), '12x');
    await kit.workspace.newPage(kit.workspace.open.value!.area);
    await tester.pumpAndSettle();
    expect(written(), isEmpty);
    expectOne(find.textContaining('“12x” is no number'));
  });

  group('date picker', () {
    final picker = find.byKey(const Key('date picker'));
    Finder inPicker(Finder finder) =>
        find.descendant(of: picker, matching: finder);
    String typed(WidgetTester tester) => tester
        .widget<TextField>(inPicker(find.byType(TextField)))
        .controller!
        .text;

    Future<void> type(WidgetTester tester, String text) async {
      await tester.enterText(inPicker(find.byType(TextField)), text);
      await tester.pumpAndSettle();
    }

    List<(String, String?)> written() => [
      for (final set in kit.applied(BridgeMutationKind.setCell))
        (
          set.row!,
          set.cell!.kind == BridgeCellKind.date ? set.cell!.text : null,
        ),
    ];

    Future<void> open(WidgetTester tester, String row) async {
      await tap(tester, cellOf(row, 'date'));
      await key(tester, LogicalKeyboardKey.enter);
    }

    testWidgets('typing and esc write nothing; Clear empties', (tester) async {
      await kit.show(tester, [TablePart(expenses)]);
      await open(tester, 'r1');
      await type(tester, '2026-10-15');
      await key(tester, LogicalKeyboardKey.escape);
      expect(picker, findsNothing);
      expect(written(), isEmpty);

      await key(tester, LogicalKeyboardKey.enter);
      await tap(tester, inPicker(find.text('Clear')));
      expect(picker, findsNothing);
      final set = kit.applied(BridgeMutationKind.setCell).single;
      expect(
        (set.row, set.field, set.cell!.kind),
        ('r1', 'date', BridgeCellKind.empty),
      );

      await tap(tester, cellOf('r2', 'date'));
      await key(tester, LogicalKeyboardKey.digit1);
      expect(picker, findsOneWidget);
      expect(typed(tester), '1');
    });

    testWidgets('⇥ writes the day typed and moves on', (tester) async {
      await kit.show(tester, [TablePart(expenses)]);
      await open(tester, 'r1');
      await key(tester, LogicalKeyboardKey.arrowDown);
      await key(tester, LogicalKeyboardKey.tab);
      expect(picker, findsNothing);
      expect(written(), [('r1', '2026-11-02')]);
      await key(tester, LogicalKeyboardKey.enter);
      expect(find.byKey(const Key('select picker')), findsOneWidget);
    });

    testWidgets('a click outside writes a day, drops a non-day', (
      tester,
    ) async {
      await kit.show(tester, [TablePart(expenses)]);
      await open(tester, 'r1');
      await type(tester, '2026-10-15');
      await tester.tapAt(const Offset(1300, 850));
      await tester.pumpAndSettle();
      expect(picker, findsNothing);
      expect(written(), [('r1', '2026-10-15')]);
      await open(tester, 'r2');
      await type(tester, 'soon');
      await tester.tapAt(const Offset(1300, 850));
      await tester.pumpAndSettle();
      expect(picker, findsNothing);
      expect(kit.inTable(find.text('“soon” is no date.')), findsNothing);
      expect(written(), [('r1', '2026-10-15')]);
    });

    for (final form in ['10/15/26', '1/1/12345', '1/1/999999']) {
      testWidgets('a year not of 4 digits is no date', (tester) async {
        await kit.show(tester, [TablePart(expenses)]);
        await open(tester, 'r1');
        await type(tester, form);
        await key(tester, LogicalKeyboardKey.enter);
        expect(picker, findsOneWidget);
        expect(kit.inTable(find.text('“$form” is no date.')), findsOneWidget);
        expect(written(), isEmpty);
      });
    }
  });
}
