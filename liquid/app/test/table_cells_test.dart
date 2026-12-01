import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:intl/intl.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/workspace/table_cells.dart';

import 'focus_kit.dart';
import 'page_kit.dart';

void main() {
  test('a number field shows its format', () {
    final numbers = NumberFormat.decimalPattern('en_US');
    BridgeNumberFormat format({
      BridgeNumberStyle style = BridgeNumberStyle.plain,
      String currency = '',
      int? decimals,
      bool thousands = true,
    }) => BridgeNumberFormat(
      style: style,
      currency: currency,
      decimals: decimals,
      thousands: thousands,
    );
    expect(fieldNumberText(null, numbers, 1234.5), '1,234.5');
    expect(fieldNumberText(format(decimals: 2), numbers, 1234.5), '1,234.50');
    expect(
      fieldNumberText(format(decimals: 0, thousands: false), numbers, 1234.5),
      '1235',
    );
    expect(
      fieldNumberText(
        format(style: BridgeNumberStyle.percent, decimals: 0),
        numbers,
        0.256,
      ),
      '26%',
    );
    expect(
      fieldNumberText(
        format(style: BridgeNumberStyle.currency, currency: 'EUR'),
        numbers,
        -1234.5,
      ),
      '-€1,234.50',
    );
  });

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

  ScrollController rowsScroll(WidgetTester tester) =>
      tester.widget<ListView>(find.byKey(const Key('table rows'))).controller!;

  testWidgets('a Table opened on a row selects its first cell', (tester) async {
    await kit.show(tester, [TablePart(expenses)]);
    kit.workspace.openTable(kit.fake.tables.single.id, row: 'r2');
    await tester.pumpAndSettle();
    await key(tester, LogicalKeyboardKey.backspace);
    expect(written(), [('r2', 'name', cell(BridgeCellKind.empty))]);
  });

  testWidgets('a click selects a cell and ⌫ clears it', (tester) async {
    await kit.show(tester, [TablePart(expenses)]);
    await clickCell(tester, 'r1', 'name');
    await key(tester, LogicalKeyboardKey.backspace);
    expect(written(), [('r1', 'name', cell(BridgeCellKind.empty))]);
    expect(kit.inTable(find.text('Groceries')), findsNothing);
  });

  testWidgets(
    '⇧⏎ inserts a row below the selected cell and ⌘⌫ deletes its row',
    (tester) async {
      await kit.show(tester, [TablePart(expenses)]);
      await clickCell(tester, 'r1', 'name');
      await tester.sendKeyDownEvent(LogicalKeyboardKey.shift);
      await key(tester, LogicalKeyboardKey.enter);
      await tester.sendKeyUpEvent(LogicalKeyboardKey.shift);
      expect(kit.applied(BridgeMutationKind.addRow).single.after, 'r1');
      expect(written(), isEmpty);
      await clickCell(tester, 'r2', 'name');
      await tester.sendKeyDownEvent(LogicalKeyboardKey.meta);
      await key(tester, LogicalKeyboardKey.backspace);
      await tester.sendKeyUpEvent(LogicalKeyboardKey.meta);
      expect(kit.applied(BridgeMutationKind.removeRow).single.row, 'r2');
    },
  );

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

  testWidgets('⏎ keeps a text edit, and esc undoes one', (tester) async {
    await kit.show(tester, [TablePart(expenses)]);
    await startEdit(tester, 'r1', 'name');
    expect(editor(), findsOneWidget);
    expect(tester.widget<TextField>(editor()).controller!.text, 'Groceries');
    await tester.enterText(editor(), 'Market');
    await key(tester, LogicalKeyboardKey.enter);
    expect(editor(), findsNothing);
    expect(written(), [('r1', 'name', text('Market'))]);
    expect(kit.inTable(find.text('Market')), findsOneWidget);

    await key(tester, LogicalKeyboardKey.enter);
    await tester.enterText(editor(), 'Bakery');
    await key(tester, LogicalKeyboardKey.escape);
    expect(editor(), findsNothing);
    expect(written(), hasLength(1));
    expect(kit.inTable(find.text('Market')), findsOneWidget);
  });

  testWidgets('a second click edits, and typing replaces it', (tester) async {
    await kit.show(tester, [TablePart(expenses)]);
    await clickCell(tester, 'r2', 'name');
    await clickCell(tester, 'r2', 'name');
    expect(editor(), findsOneWidget);
    await key(tester, LogicalKeyboardKey.escape);
    await key(tester, LogicalKeyboardKey.keyG);
    expect(tester.widget<TextField>(editor()).controller!.text, 'g');
    await key(tester, LogicalKeyboardKey.tab);
    expect(written(), [('r2', 'name', text('g'))]);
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

  testWidgets('scrolling sideways keeps an edit in view', (tester) async {
    await kit.show(tester, [
      TablePart(
        expenses,
        fields: [
          ...expenseFields,
          for (var number = 1; number < 6; number++)
            BridgeField(
              id: 'f$number',
              name: 'Field $number',
              kind: BridgeFieldKind.text,
              options: const [],
              formula: '',
            ),
        ],
      ),
    ]);
    await startEdit(tester, 'r1', 'amount');
    await tester.enterText(editor(), '7');
    final sideways = tester
        .widget<SingleChildScrollView>(find.byKey(const Key('table columns')))
        .controller!;
    sideways.jumpTo(150);
    await tester.pumpAndSettle();
    expect(tester.widget<TextField>(editor()).controller!.text, '7');
    expect(tester.widget<TextField>(editor()).focusNode!.hasFocus, isTrue);
    expect(written(), isEmpty);
    tester.testTextInput.enterText('78');
    await key(tester, LogicalKeyboardKey.enter);
    expect(written().single.$3.number, 78);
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

  testWidgets('an edit of a scrolled-out cell brings it back', (tester) async {
    await kit.show(tester, [TablePart(namedRows(1, 30))]);
    await clickCell(tester, 'r2', 'name');
    final rows = rowsScroll(tester);
    rows.jumpTo(rows.position.maxScrollExtent);
    await tester.pumpAndSettle();
    await key(tester, LogicalKeyboardKey.enter);
    expect(editor(), findsOneWidget);
    tester.testTextInput.enterText('Second');
    await key(tester, LogicalKeyboardKey.enter);
    expect(written(), [('r2', 'name', text('Second'))]);
  });

  testWidgets('an edit of the last row ends when removed', (tester) async {
    await kit.show(tester, [TablePart(expenses)]);
    final table = kit.fake.views[kit.page]!.single.block;
    await startEdit(tester, 'r2', 'name');
    await tester.enterText(editor(), 'Power');
    kit.fake.putRows(kit.page, table, [kit.fake.rows[table]!.first]);
    await tester.pumpAndSettle();
    expect(editor(), findsNothing);
    await tester.tap(kit.inTable(find.text('New')));
    await tester.pumpAndSettle();
    await key(tester, LogicalKeyboardKey.backspace);
    expect(
      written().where((write) => write.$1 != 'r2'),
      isEmpty,
      reason: 'the new row comes up unselected',
    );
  });

  testWidgets(
    'a click in the edited cell keeps the edit',
    variant: TargetPlatformVariant.only(TargetPlatform.macOS),
    (tester) async {
      await kit.show(tester, [TablePart(expenses)]);
      await startEdit(tester, 'r1', 'name');
      await tester.enterText(editor(), 'Market');
      await tester.tapAt(
        tester.getRect(cellOf('r1', 'name')).bottomRight - const Offset(4, 4),
        kind: PointerDeviceKind.mouse,
      );
      await tester.pumpAndSettle();
      expect(tester.widget<TextField>(editor()).controller!.text, 'Market');
      expect(written(), isEmpty);
    },
  );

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

  testWidgets('a refused tick leaves the next click ticking', (tester) async {
    await kit.show(tester, [TablePart(expenses)]);
    kit.fake.refuseKinds = {BridgeMutationKind.setCell};
    await clickCell(tester, 'r2', 'paid');
    expectOne(find.textContaining('Liquid did not save this change'));
    kit.fake.refuseKinds = {};
    await clickCell(tester, 'r2', 'paid');
    expect(written().single.$3.checked, isTrue);
  });
}
