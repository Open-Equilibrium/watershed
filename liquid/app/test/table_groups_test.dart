import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/workspace/cell_values.dart';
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

  final grip = find.byKey(const Key('row menu button'));

  Finder cell(String row) =>
      kit.inTable(find.byKey(ValueKey('cell $row name')));

  late TestGesture mouse;

  Future<void> show(WidgetTester tester) async {
    await kit.show(tester, [TablePart(expenseRows)]);
    mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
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
    expect(applied(BridgeMutationKind.setCell), isEmpty);
    final moved = applied(BridgeMutationKind.moveRow).single;
    expect((moved.row, moved.after), ('r3', null));
    expect((moved.field, moved.cell?.text), ('category', 'food'));
  });

  testWidgets('a row dropped on a group header takes its value only', (
    tester,
  ) async {
    await show(tester);
    await groupBy(tester, 'category');
    await dragRowOnto(
      tester,
      'r1',
      find.descendant(
        of: find.byKey(const Key('group header')).last,
        matching: find.text('Home'),
      ),
    );
    final set = applied(BridgeMutationKind.setCell).single;
    expect((set.row, set.field, set.cell?.text), ('r1', 'category', 'home'));
    expect(applied(BridgeMutationKind.moveRow), isEmpty);
  });
}
