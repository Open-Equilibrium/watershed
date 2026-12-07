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

  Future<void> clickCell(WidgetTester tester, String row, String field) async {
    await tester.tap(cellOf(row, field));
    await tester.pumpAndSettle();
  }

  Future<void> startEdit(WidgetTester tester, String row, String field) async {
    await clickCell(tester, row, field);
    await key(tester, LogicalKeyboardKey.enter);
  }

  List<BridgeRow> namedRows(int from, int to) => [
    for (var number = from; number <= to; number++) namedRow(number),
  ];

  testWidgets('a click selects a cell and ⌫ clears it', (tester) async {
    await kit.show(tester, [TablePart(expenses)]);
    await clickCell(tester, 'r1', 'name');
    await key(tester, LogicalKeyboardKey.backspace);
    expect(written(), [('r1', 'name', cell(BridgeCellKind.empty))]);
    expect(kit.inTable(find.text('Groceries')), findsNothing);
  });

  testWidgets('the arrows and ⇥ move the selection', (tester) async {
    await kit.show(tester, [TablePart(expenses)]);
    await clickCell(tester, 'r1', 'name');
    await key(tester, LogicalKeyboardKey.arrowRight);
    await key(tester, LogicalKeyboardKey.delete);
    await key(tester, LogicalKeyboardKey.arrowDown);
    await key(tester, LogicalKeyboardKey.delete);
    await tester.sendKeyDownEvent(LogicalKeyboardKey.shift);
    await key(tester, LogicalKeyboardKey.tab);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.shift);
    await key(tester, LogicalKeyboardKey.delete);
    await clickCell(tester, 'r1', 'amount');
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

  testWidgets(
    'a number edits in the person\'s format, and one that is none stays to be fixed',
    (tester) async {
      await kit.show(tester, [TablePart(expenses)]);
      await startEdit(tester, 'r1', 'amount');
      expect(tester.widget<TextField>(editor()).controller!.text, '84.2');
      await tester.enterText(editor(), '42.5x');
      await key(tester, LogicalKeyboardKey.enter);
      expect(editor(), findsOneWidget);
      expect(kit.inTable(find.text('“42.5x” is no number.')), findsOneWidget);
      expect(written(), isEmpty);
      await tester.enterText(editor(), '1,042.5');
      await key(tester, LogicalKeyboardKey.enter);
      expect(written().single.$3.number, 1042.5);
      expect(written().single.$3.kind, BridgeCellKind.number);
    },
  );

  testWidgets('a checkbox ticks on a click and on Space', (tester) async {
    await kit.show(tester, [TablePart(expenses)]);
    await clickCell(tester, 'r2', 'paid');
    await key(tester, LogicalKeyboardKey.space);
    expect(written().map((write) => write.$3.checked), [true, false]);
  });

  testWidgets('an edit goes to its row as rows change, and keeps taking keys', (
    tester,
  ) async {
    await kit.show(tester, [TablePart(expenses)]);
    final table = kit.fake.views[kit.page]!.single.block;
    await startEdit(tester, 'r2', 'name');
    await tester.enterText(editor(), 'Power');
    kit.fake.putRows(kit.page, table, [kit.fake.rows[table]![1]]);
    await tester.pumpAndSettle();
    expect(editor(), findsOneWidget);
    await key(tester, LogicalKeyboardKey.enter);
    expect(written(), [('r2', 'name', text('Power'))]);
  });

  testWidgets('an open edit is kept on leaving or quitting', (tester) async {
    await kit.show(tester, [TablePart(expenses)]);
    await startEdit(tester, 'r1', 'name');
    await tester.enterText(editor(), 'Market');
    await kit.workspace.drain();
    await tester.pumpAndSettle();
    expect(written(), [('r1', 'name', text('Market'))]);

    await startEdit(tester, 'r2', 'name');
    await tester.enterText(editor(), 'Power');
    await kit.workspace.newPage(kit.workspace.open.value!.area);
    await tester.pumpAndSettle();
    expect(written().last, ('r2', 'name', text('Power')));
  });

  testWidgets('keys typed before the editor still count', (tester) async {
    await kit.show(tester, [TablePart(expenses)]);
    await clickCell(tester, 'r1', 'name');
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

  testWidgets('an edit whose row moves out of what was read is still written', (
    tester,
  ) async {
    await kit.show(tester, [TablePart(expenses)]);
    final table = kit.fake.views[kit.page]!.single.block;
    await startEdit(tester, 'r2', 'name');
    await tester.enterText(editor(), 'Power');
    final rows = kit.fake.rows[table]!;
    kit.fake.putRows(kit.page, table, [
      rows[0],
      ...namedRows(10, 159),
      rows[1],
    ]);
    await tester.pumpAndSettle();
    expect(written(), [('r2', 'name', text('Power'))]);
    expect(kit.workspace.problem.value, isNull);
  });

  testWidgets('quick clicks and a held Space tick once each', (tester) async {
    await kit.show(tester, [TablePart(expenses)]);
    final reads = kit.fake.deferred = [];
    kit.fake.deferredKinds = {BridgeQueryKind.database};
    await tester.tap(cellOf('r2', 'paid'));
    await tester.pump();
    await tester.tap(cellOf('r2', 'paid'));
    await tester.pump();
    await tester.sendKeyEvent(LogicalKeyboardKey.space);
    await tester.sendKeyRepeatEvent(LogicalKeyboardKey.space);
    await tester.pump();
    kit.fake.deferred = null;
    for (final read in reads) {
      read.complete();
    }
    await tester.pumpAndSettle();
    expect(written().map((write) => write.$3.checked), [true, false, true]);
  });

  testWidgets('the first value typed into an empty Text field sets its kind, '
      'in one write', (tester) async {
    const note = BridgeField(
      id: 'note',
      name: 'Note',
      kind: BridgeFieldKind.text,
      options: [],
      formula: '',
    );
    const other = BridgeField(
      id: 'other',
      name: 'Other',
      kind: BridgeFieldKind.text,
      options: [],
      formula: '',
    );
    await kit.show(tester, [
      TablePart(expenses, fields: [expenseFields.first, note, other]),
    ]);
    await startEdit(tester, 'r1', 'note');
    await tester.enterText(editor(), '12');
    await key(tester, LogicalKeyboardKey.enter);
    final set = kit.applied(BridgeMutationKind.setFirstCell).single;
    expect(
      (set.row, set.field, set.fieldKind),
      ('r1', 'note', BridgeFieldKind.number),
    );
    expect(set.cell?.number, 12);
    await startEdit(tester, 'r2', 'other');
    await tester.enterText(editor(), 'Tuesday');
    await key(tester, LogicalKeyboardKey.enter);
    expect(kit.applied(BridgeMutationKind.setFirstCell), hasLength(1));
    expect(written(), [('r2', 'other', text('Tuesday'))]);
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
}
