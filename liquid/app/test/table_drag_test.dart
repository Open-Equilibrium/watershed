import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'page_kit.dart';

void main() {
  final kit = PageKit();

  final rows = [
    expenseRow('r1', 'Groceries', '2026-11-01', 'food', 84.2, true),
    expenseRow('r2', 'Electricity', '2026-10-30', 'home', 96, false),
    expenseRow('r3', 'Rent', '2026-10-27', 'home', 950, true),
  ];

  BridgeView view() => kit.fake.views[kit.page]!.firstWhere(
    (view) => view.kind == BridgeBlockKind.database,
  );

  final grip = find.byKey(const Key('row menu button'));

  Finder cell(String row) =>
      kit.inTable(find.byKey(ValueKey('cell $row name')));

  late TestGesture mouse;

  Future<void> show(WidgetTester tester) async {
    await kit.show(tester, [TablePart(rows)]);
    mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
    await mouse.addPointer(location: const Offset(1300, 850));
    addTearDown(mouse.removePointer);
  }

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

  testWidgets('a row dragged by its grip moves above the row it is dropped '
      'on', (tester) async {
    await show(tester);
    await dragRowOnto(tester, 'r3', cell('r1'));
    final moved = applied(BridgeMutationKind.moveRow).single;
    expect((moved.row, moved.after), ('r3', null));
    expect(applied(BridgeMutationKind.setCell), isEmpty);
  });

  testWidgets('a row dropped on a lower row lands right above it', (
    tester,
  ) async {
    await show(tester);
    await dragRowOnto(tester, 'r1', cell('r3'));
    final moved = applied(BridgeMutationKind.moveRow).single;
    expect((moved.row, moved.after), ('r1', 'r2'));
  });

  testWidgets('a row dropped on a row of another group takes its value and '
      'moves there', (tester) async {
    await show(tester);
    await groupBy(tester, 'category');
    await dragRowOnto(tester, 'r3', cell('r1'));
    final set = applied(BridgeMutationKind.setCell).single;
    expect((set.row, set.field, set.cell?.text), ('r3', 'category', 'food'));
    final moved = applied(BridgeMutationKind.moveRow).single;
    expect((moved.row, moved.after), ('r3', null));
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
