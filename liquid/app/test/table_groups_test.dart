import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/workspace/row_popover.dart';
import 'package:liquid/src/workspace/table_groups.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'page_kit.dart';

void main() {
  final kit = PageKit();

  final rows = [
    expenseRow('r1', 'Groceries', '2026-11-01', 'food', 84.2, true),
    expenseRow('r2', 'Electricity', '2026-10-30', 'home', 96, false),
    expenseRow('r3', 'Rent', '2026-10-27', 'home', 950, true),
    namedRow(4),
  ];

  BridgeView view() => kit.fake.views[kit.page]!.firstWhere(
    (view) => view.kind == BridgeBlockKind.database,
  );

  Future<void> groupBy(WidgetTester tester, String field) async {
    await kit.workspace.apply(
      mutation(
        BridgeMutationKind.setTabGroup,
        page: kit.page,
        view: view().id,
        tab: view().tabs.first.id,
        field: field,
      ),
    );
    await tester.pumpAndSettle();
  }

  List<String> shownTop(WidgetTester tester, List<String> texts) {
    final tops = {
      for (final text in texts)
        if (kit.inTable(find.text(text)).evaluate().isNotEmpty)
          text: tester.getTopLeft(kit.inTable(find.text(text)).first).dy,
    };
    return tops.keys.toList()..sort((a, b) => tops[a]!.compareTo(tops[b]!));
  }

  testWidgets('a grouped Table shows its rows under each option, the empty '
      'group first', (tester) async {
    await kit.show(tester, [TablePart(rows)]);
    await groupBy(tester, 'category');
    expect(find.byKey(const Key('group header')), findsNWidgets(3));
    const order = [
      'No Category',
      'Row 4',
      'Food',
      'Groceries',
      'Home',
      'Electricity',
      'Rent',
    ];
    expect(shownTop(tester, order), order);
    expect(kit.inTable(find.text('4 rows')), findsOneWidget);
  });

  testWidgets('a Table groups by a text field in value order', (tester) async {
    await kit.show(tester, [TablePart(rows)]);
    await groupBy(tester, 'name');
    expect(find.byKey(const Key('group header')), findsNWidgets(4));
    const order = ['Electricity', 'Groceries', 'Rent', 'Row 4'];
    expect(shownTop(tester, order), order);
  });

  test('a date group filters the days of its week or month', () {
    const day = BridgeField(
      id: 'day',
      name: 'Day',
      kind: BridgeFieldKind.date,
      options: [],
      formula: '',
    );
    final monday = textValue(BridgeCellKind.date, '2026-11-02');
    final week = groupFilter(day, monday, BridgeGroupUnit.week);
    expect((week.matches, week.until), (BridgeMatch.between, '2026-11-08'));
    final first = textValue(BridgeCellKind.date, '2026-11-01');
    final month = groupFilter(day, first, BridgeGroupUnit.month);
    expect((month.matches, month.until), (BridgeMatch.between, '2026-11-30'));
    expect(
      groupFilter(day, monday, BridgeGroupUnit.day).matches,
      BridgeMatch.is_,
    );
  });

  testWidgets('folding a group hides its rows for everyone', (tester) async {
    await kit.show(tester, [TablePart(rows)]);
    await groupBy(tester, 'category');
    await tester.tap(
      find.descendant(
        of: find.byKey(const Key('group header')).at(2),
        matching: find.byKey(const Key('fold group')),
      ),
    );
    await tester.pumpAndSettle();
    expect([for (final cell in view().tabs.first.folded) cell.text], ['home']);
    expect(kit.inTable(find.text('Rent')), findsNothing);
    expect(kit.inTable(find.text('Groceries')), findsOneWidget);
    expect(kit.inTable(find.text('4 rows')), findsOneWidget);
  });

  testWidgets('a grouped Table with totals shows each shown group\'s subtotal '
      'under its rows, and a folded group none', (tester) async {
    await kit.show(tester, [TablePart(rows)]);
    await groupBy(tester, 'category');
    await kit.workspace.apply(
      mutation(
        BridgeMutationKind.setTabTotal,
        page: kit.page,
        view: view().id,
        tab: view().tabs.first.id,
        field: 'amount',
        total: BridgeTotal.sum,
      ),
    );
    await tester.pumpAndSettle();
    expect(kit.inTable(find.textContaining('Sum 1,046')), findsOneWidget);
    expect(kit.inTable(find.textContaining('Sum 84.2')), findsOneWidget);

    await tester.tap(
      find.descendant(
        of: find.byKey(const Key('group header')).at(2),
        matching: find.byKey(const Key('fold group')),
      ),
    );
    await tester.pumpAndSettle();
    expect(kit.inTable(find.textContaining('Sum 1,046')), findsNothing);
    expect(kit.inTable(find.textContaining('Sum 84.2')), findsOneWidget);
  });
}
