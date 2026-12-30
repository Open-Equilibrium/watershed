import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/workspace/cell_values.dart';
import 'package:liquid/src/workspace/table_groups.dart';

import 'core_kit.dart';
import 'focus_kit.dart';

void main() {
  final kit = CoreKit();

  final rows = [...expenseRows, namedRow(4)];

  BridgeView view() => kit.views.firstWhere((view) => view.kind == .database);

  Future<void> groupBy(WidgetTester tester, String field) async {
    await kit.workspace.apply(
      mutation(
        .setTabGroup,
        page: kit.page,
        view: view().id,
        tab: view().tabs.first.id,
        field: kit.id(field),
      ),
    );
    await tester.pumpAndSettle();
  }

  testWidgets('a grouped Table with totals shows each shown group\'s subtotal '
      'under its rows, and a folded group none', (tester) async {
    await kit.show(tester, [TablePart(rows)]);
    await groupBy(tester, 'category');
    await kit.workspace.apply(
      mutation(
        .setTabTotal,
        page: kit.page,
        view: view().id,
        tab: view().tabs.first.id,
        field: kit.id('amount'),
        total: .sum,
      ),
    );
    await tester.pumpAndSettle();
    expectOne(kit.inTable(find.textContaining('Sum 1,046')));
    expectOne(kit.inTable(find.textContaining('Sum 84.2')));

    await tap(
      tester,
      inside(
        find.byKey(const Key('group header')).at(2),
        find.byKey(const Key('fold group')),
      ),
    );
    expectNone(kit.inTable(find.textContaining('Sum 1,046')));
    expectOne(kit.inTable(find.textContaining('Sum 84.2')));
  });

  final grip = find.byKey(const Key('row menu button'));

  Finder cell(String row) => kit.inTable(
    find.byKey(ValueKey('cell ${kit.id(row)} ${kit.id('name')}')),
  );

  late TestGesture mouse;

  Future<void> show(WidgetTester tester) async {
    await kit.show(tester, [TablePart(expenseRows)]);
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
      mutation(.addRow, page: kit.page, block: view().block),
    );
    await tester.pumpAndSettle();
    expectNone(find.byKey(const Key('row menu')));
  });

  testWidgets('a row dropped on a group header takes its value only', (
    tester,
  ) async {
    await show(tester);
    await groupBy(tester, 'category');
    await dragRowOnto(
      tester,
      'r1',
      inside(find.byKey(const Key('group header')).last, find.text('Home')),
    );
    final set = applied(.setCell).single;
    expect(
      (kit.nameOf(set.row), kit.nameOf(set.field), kit.nameOf(set.cell?.text)),
      ('r1', 'category', 'home'),
    );
    expect(applied(.moveRow), isEmpty);
  });

  test('a window that starts inside a group reads from that row', () {
    final group = BridgeGroup(
      value: textValue(.text, 'a'),
      count: 3,
      again: 0,
      spread: 0,
      rows: const [],
      totals: const [],
    );
    final parts = GroupLines([group], (_) => false).within(1, 9);
    expect(parts.map((part) => (part.start, part.count)), [(1, 2)]);
  });

  test('a week group filters the days up to its Sunday', () {
    const day = BridgeField(
      id: 'day',
      name: 'Day',
      kind: .date,
      options: [],
      formula: '',
    );
    final week = groupFilter(day, textValue(.date, '2026-11-02'), .week);
    expect(week.until, '2026-11-08');
  });
}
