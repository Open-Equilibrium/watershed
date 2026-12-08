import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/rust/api/workspace.dart';

import 'focus_kit.dart';
import 'page_kit.dart';

void main() {
  final kit = PageKit(statusBar: true);

  Finder cell(String row, String field) =>
      kit.inTable(find.byKey(ValueKey('cell $row $field')));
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
      (set.row!, set.cell!.kind == BridgeCellKind.date ? set.cell!.text : null),
  ];

  Future<void> open(WidgetTester tester, String row) async {
    await tap(tester, cell(row, 'date'));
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

    await tap(tester, cell('r2', 'date'));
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

  testWidgets('a click outside writes a day, drops a non-day', (tester) async {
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
}
