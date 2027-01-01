import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/workspace/table_block.dart';
import 'package:liquid/src/workspace/table_tabs.dart' show copiedTab;

import 'core_kit.dart';
import 'focus_kit.dart';

void main() {
  final kit = CoreKit();

  Future<void> pressAcrossRefresh(WidgetTester tester, String action) async {
    await kit.show(tester, [
      TablePart([namedRow(1), namedRow(2), namedRow(3)]),
    ]);
    kit.retab((tab) => copiedTab(tab, layout: .list));
    await tester.pumpAndSettle();
    final box = find.byKey(ValueKey('$action ${kit.id('r2')}'));
    final press = await tester.startGesture(tester.getCenter(box));
    kit.change(mutation(.removeRow, block: kit.blockAt(0), row: kit.id('r1')));
    await tester.idle();
    await press.up();
    await tester.pumpAndSettle();
  }

  testWidgets('List Tick follows the pressed row across a refresh', (
    tester,
  ) async {
    await pressAcrossRefresh(tester, 'tick');
    expect(kit.nameOf(kit.applied(.setCell).single.row), 'r2');
  });

  testWidgets('List bulk edit keeps the pressed row across a refresh', (
    tester,
  ) async {
    await pressAcrossRefresh(tester, 'pick');
    await tap(tester, keyed('set field'));
    await tap(tester, find.byKey(ValueKey('set field ${kit.id('paid')}')));
    await tap(tester, keyed('set value true'));
    final paid = kit.core
        .rowsOf(kit.blockAt(0))
        .where((r) => r.cells.any((c) => c.value.checked));
    expect(kit.nameOf(paid.single.id), 'r2');
  });

  testWidgets('A fresh List does not claim dropped files for Table cells', (
    tester,
  ) async {
    await kit.show(tester, []);
    final block = kit
        .change(
          mutation(
            .addDatabaseBlock,
            page: kit.page,
            text: 'Tasks',
            layout: .list,
          ),
        )
        .block!;
    kit.change(mutation(.addRow, block: block, last: true));
    await tester.pumpAndSettle();
    final list = tester.widget<TableBlock>(find.byType(TableBlock));
    final zone = list.views.cellDrops[list.view.id]!;
    expect(zone.hover(tester.getCenter(keyed('table rows'))), isFalse);
  });

  testWidgets('List New follows its group when a row disappears', (
    tester,
  ) async {
    await kit.show(tester, [TablePart(expenseRows)]);
    kit.retab(
      (tab) => copiedTab(tab, layout: .list, group: (kit.id('category'),)),
    );
    await tester.pumpAndSettle();
    await tabTo(tester, keyed('table grid'));
    await key(tester, .arrowDown);
    await key(tester, .arrowDown);
    final table = kit.blockAt(0);
    kit.change(mutation(.removeRow, block: table, row: kit.id('r1')));
    await tester.pumpAndSettle();
    await key(tester, .enter);
    await tester.enterText(keyed('new row title'), 'Lunch');
    await key(tester, .enter);
    final added = kit.core.rowsOf(table).last;
    expect(
      added.cells.map((c) => kit.nameOf(c.value.text)),
      containsAll(['Lunch', 'food']),
    );
  });

  testWidgets('List F2 edits a date title and Escape returns to the row', (
    tester,
  ) async {
    await kit.show(tester, [
      TablePart(
        [
          rowWith('r1', {'date': cell(.date, text: '2026-10-27')}),
        ],
        fields: [expenseFields[1]],
      ),
    ]);
    kit.retab((tab) => copiedTab(tab, layout: .list));
    await tester.pumpAndSettle();
    await tabTo(tester, keyed('table grid'));
    await key(tester, .arrowDown);
    await key(tester, .f2);
    expectOne(keyed('date picker'));
    await key(tester, .escape);
    await key(tester, .arrowDown);
    await key(tester, .enter);
    expectOne(keyed('new row title'));
  });
}
