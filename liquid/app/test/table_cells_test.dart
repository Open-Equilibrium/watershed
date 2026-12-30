import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/database.dart';

import 'core_kit.dart';
import 'focus_kit.dart';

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

  testWidgets('keys typed before the editor still count', (tester) async {
    await kit.show(tester, [TablePart(expenses)]);
    await tap(tester, cellOf('r1', 'name'));
    await tester.sendKeyEvent(.keyA);
    await key(tester, .keyB);
    expect(tester.widget<TextField>(editor()).controller!.text, 'ab');
  });

  testWidgets('a dead key opens a selected cell with its letter', (
    tester,
  ) async {
    await kit.show(tester, [TablePart(expenses)]);
    await tap(tester, cellOf('r1', 'name'));
    final system = tester.testTextInput;
    system.updateEditingValue(
      const TextEditingValue(
        text: '´',
        selection: .collapsed(offset: 1),
        composing: TextRange(start: 0, end: 1),
      ),
    );
    await tester.sendKeyEvent(.keyE);
    expectNone(editor());
    system.updateEditingValue(
      const TextEditingValue(text: 'é', selection: .collapsed(offset: 1)),
    );
    await key(tester, .keyT);
    expect(tester.widget<TextField>(editor()).controller!.text, 'ét');
  }, variant: TargetPlatformVariant.only(.linux));

  testWidgets('a dead key out of sight still opens a cell with its letter', (
    tester,
  ) async {
    await kit.show(tester, [TablePart(expenses)]);
    await tap(tester, cellOf('r1', 'name'));
    final cells = primaryFocus!;
    cells.onKeyEvent!(
      cells,
      const KeyDownEvent(
        physicalKey: .equal,
        logicalKey: .equal,
        timeStamp: .zero,
      ),
    );
    await tester.sendKeyEvent(.shiftLeft);
    await tester.sendKeyEvent(.keyE);
    expectNone(editor());
    tester.testTextInput.updateEditingValue(
      const TextEditingValue(text: 'é', selection: .collapsed(offset: 1)),
    );
    await key(tester, .keyT);
    expect(tester.widget<TextField>(editor()).controller!.text, 'ét');
  }, variant: TargetPlatformVariant.only(.linux));

  testWidgets('an arrow or ⇥ after a dead key leaves the focus in the Table', (
    tester,
  ) async {
    await kit.show(tester, [TablePart(expenses)]);
    await tap(tester, cellOf('r1', 'name'));
    final cells = primaryFocus!;
    for (final next in <LogicalKeyboardKey>[.arrowDown, .tab]) {
      cells.onKeyEvent!(
        cells,
        const KeyDownEvent(
          physicalKey: .equal,
          logicalKey: .equal,
          timeStamp: .zero,
        ),
      );
      await key(tester, next);
      expect(primaryFocus, cells);
    }
  }, variant: TargetPlatformVariant.only(.linux));

  testWidgets('Space ticks a checkbox', (tester) async {
    await kit.show(tester, [TablePart(expenses)]);
    await tap(tester, cellOf('r2', 'paid'));
    await key(tester, .space);
    expect(written().map((write) => write.$3.checked), [true, false]);
  });

  testWidgets('a number that is none says so on leaving', (tester) async {
    await kit.show(tester, [TablePart(expenses)]);
    await tap(tester, cellOf('r1', 'amount'));
    await key(tester, .enter);
    await tester.enterText(editor(), '12x');
    kit.workspace.newPage(kit.workspace.open.value!.area);
    await tester.pumpAndSettle();
    expectOne(find.textContaining('“12x” is no number'));
  });

  testWidgets('an edit of a removed row is still sent', (tester) async {
    await kit.show(tester, [TablePart(expenses)]);
    await tap(tester, cellOf('r2', 'name'));
    await key(tester, .enter);
    await tester.enterText(editor(), 'Power');
    final table = kit.views.single.block;
    kit.change(mutation(.removeRow, block: table, row: kit.id('r2')));
    await tester.pumpAndSettle();
    expect(written().map((write) => (write.$1, write.$3.text)), [
      ('r2', 'Power'),
    ]);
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
