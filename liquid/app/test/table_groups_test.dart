import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/workspace/table_tabs.dart' show copiedTab;

import 'core_kit.dart';
import 'focus_kit.dart';

void main() {
  final kit = CoreKit();

  Future<void> groupBy(WidgetTester tester, String field) async {
    kit.retab((tab) => copiedTab(tab, group: (kit.id(field),)));
    await tester.pumpAndSettle();
  }

  final grip = find.byKey(const Key('row menu button'));

  Finder cell(String row) => kit.inTable(
    find.byKey(ValueKey('cell ${kit.id(row)} ${kit.id('name')}')),
  );

  late TestGesture mouse;

  Future<void> show(WidgetTester tester, [TablePart? table]) async {
    await kit.show(tester, [table ?? TablePart(expenseRows)]);
    mouse = await tester.createGesture(kind: .mouse);
    await mouse.addPointer(location: const Offset(1300, 850));
    addTearDown(mouse.removePointer);
  }

  Future<void> dragRowOnto(WidgetTester tester, String row, Finder onto) async {
    await mouse.moveTo(tester.getCenter(cell(row)));
    await tester.pumpAndSettle();
    await tester.timedDrag(
      grip,
      tester.getCenter(onto) - tester.getCenter(grip),
      const Duration(milliseconds: 400),
    );
    await tester.pumpAndSettle();
  }

  List<BridgeMutation> applied(BridgeMutationKind kind) =>
      kit.applied(kind).toList();

  testWidgets('group sums move with their column', (tester) async {
    await show(tester);
    await tester.binding.setSurfaceSize(const Size(730, 900));
    final amount = kit.id('amount');
    kit.retab(
      (tab) => copiedTab(
        tab,
        group: (kit.id('category'),),
        totals: [BridgeFieldTotal(field: amount, total: .sum)],
      ),
    );
    await tester.pumpAndSettle();
    final scroll = tester
        .widget<SingleChildScrollView>(keyed('table columns'))
        .controller!;
    scroll.jumpTo(scroll.position.maxScrollExtent);
    await tester.pumpAndSettle();
    expect(scroll.offset, greaterThan(0));
    final sum = find.textContaining('Sum 84.2', findRichText: true).first;
    final value = find.byKey(ValueKey('cell ${kit.id('r1')} $amount'));
    expect(
      tester
          .getRect(value)
          .contains(
            Offset(tester.getCenter(sum).dx, tester.getCenter(value).dy),
          ),
      isTrue,
    );
  });

  for (final grouped in [false, true]) {
    testWidgets('Table scroll returns with its tab, grouped=$grouped', (
      tester,
    ) async {
      await show(tester, TablePart(List.generate(90, namedRow)));
      await tester.binding.setSurfaceSize(const Size(730, 900));
      if (grouped) await groupBy(tester, 'category');
      final view = kit.views.single;
      final table = view.block;
      final first = view.tabs.first.id;
      await kit.workspace.apply(
        mutation(
          .addTab,
          page: kit.page,
          view: view.id,
          after: first,
          tabs: [tabOf(.table, name: 'Other')],
        ),
      );

      kit.workspace.openTable(table);
      await tester.pumpAndSettle();
      ScrollController scroll() =>
          tester.widget<ListView>(keyed('table rows')).controller!;
      ScrollController across() => tester
          .widget<SingleChildScrollView>(keyed('table columns'))
          .controller!;
      final right = across().position.maxScrollExtent;
      expect(right, greaterThan(0));
      scroll().jumpTo(1200);
      across().jumpTo(right);
      await tester.pumpAndSettle();
      await kit.workspace.openPageById(kit.page, aside: true);
      await tester.pumpAndSettle();
      expect(scroll().offset, 0);
      kit.workspace.openTable(table);
      await tester.pumpAndSettle();
      expect((scroll().offset, across().offset), (1200, right));
      await tapText(tester, 'Other');
      expect((scroll().offset, across().offset), (0, 0));
      await tap(tester, keyed('tab $first'));
      expect((scroll().offset, across().offset), (1200, right));
    });
  }

  testWidgets('a Table day move keeps the dragged time and zone', (
    tester,
  ) async {
    const time = 'T14:30[Europe/Vienna]';
    await show(
      tester,
      TablePart([
        expenseRow('r1', 'Lunch', '2026-07-14$time', 'food', 1, true),
        expenseRow(
          'r2',
          'Rent',
          '2026-07-15T09:00[Europe/London]',
          'home',
          80,
          true,
        ),
      ]),
    );
    kit.retab(
      (tab) => copiedTab(tab, group: (kit.id('date'),), groupUnit: .day),
    );
    await tester.pumpAndSettle();
    await dragRowOnto(tester, 'r1', cell('r2'));
    expect(applied(.setCell).single.cell?.text, '2026-07-15$time');
  });

  testWidgets('a row dropped on a row of another group takes its value and '
      'moves there', (tester) async {
    await show(tester);
    await groupBy(tester, 'category');
    await dragRowOnto(tester, 'r3', cell('r1'));
    expect(applied(.setCell), isEmpty);
    final moved = applied(.moveRow).single;
    expect((kit.nameOf(moved.row), kit.nameOf(moved.after)), ('r3', null));
    expect(
      (kit.nameOf(moved.field), kit.nameOf(moved.cell?.text)),
      ('category', 'food'),
    );
  });

  testWidgets('Insert above goes above the row, and a row that moves closes '
      'its menu', (tester) async {
    await show(tester);
    Future<void> openMenu() async {
      await mouse.moveTo(tester.getCenter(cell('r2')));
      await tester.pumpAndSettle();
      await tap(tester, grip);
    }

    await openMenu();
    await tap(tester, find.text('Insert above'));
    expect(kit.nameOf(applied(.addRow).single.after), 'r1');
    await openMenu();
    await kit.workspace.apply(
      mutation(.addRow, page: kit.page, block: kit.views.first.block),
    );
    await tester.pumpAndSettle();
    expectNone(find.byKey(const Key('row menu')));
  });
}
