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

  final rows = [...expenseRows, namedRow(4)];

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
