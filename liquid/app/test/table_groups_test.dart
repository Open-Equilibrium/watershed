import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/workspace/cell_values.dart';
import 'package:liquid/src/workspace/table_groups.dart';

import 'focus_kit.dart';
import 'core_kit.dart';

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

  test('a date group filters the days of its week or month', () {
    const day = BridgeField(
      id: 'day',
      name: 'Day',
      kind: .date,
      options: [],
      formula: '',
    );
    final monday = textValue(.date, '2026-11-02');
    final week = groupFilter(day, monday, .week);
    expect((week.matches, week.until), (BridgeMatch.between, '2026-11-08'));
    final first = textValue(.date, '2026-11-01');
    final month = groupFilter(day, first, .month);
    expect((month.matches, month.until), (BridgeMatch.between, '2026-11-30'));
    expect(groupFilter(day, monday, .day).matches, BridgeMatch.is_);
  });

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
    await tap(tester, find.byKey(const Key('fold group')).first);
    expect(view().tabs.first.folded, hasLength(2));
    expectNone(kit.inTable(find.textContaining('Sum 1,046')));
  });

  final grip = find.byKey(const Key('row menu button'));

  Finder cell(String row) => kit.inTable(
    find.byKey(ValueKey('cell ${kit.id(row)} ${kit.id('name')}')),
  );

  late TestGesture mouse;

  Future<void> show(
    WidgetTester tester, {
    List<BridgeField> fields = expenseFields,
  }) async {
    await kit.show(tester, [TablePart(expenseRows, fields: fields)]);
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

  testWidgets('a row dropped on a row of another month takes its day', (
    tester,
  ) async {
    await show(tester);
    await groupBy(tester, 'date');
    await dragRowOnto(tester, 'r1', cell('r2'));
    final moved = applied(.moveRow).single;
    expect(
      (kit.nameOf(moved.row), kit.nameOf(moved.field), moved.cell?.text),
      ('r1', 'date', '2026-10-30'),
    );
  });

  testWidgets('rows without a result change places in the group they share', (
    tester,
  ) async {
    const share = BridgeField(
      id: 'share',
      name: 'Share',
      kind: .formula,
      options: [],
      formula: 'IF({amount} > 90, 1 / 0, "")',
    );
    await show(tester, fields: [...expenseFields, share]);
    await groupBy(tester, 'share');
    expectOne(find.byKey(const Key('group header')));
    await dragRowOnto(tester, 'r3', cell('r1'));
    final moved = applied(.moveRow).single;
    expect(
      (kit.nameOf(moved.row), moved.after, moved.field),
      ('r3', null, null),
    );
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
}
