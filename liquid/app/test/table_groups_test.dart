import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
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
      mutation(.addRow, page: kit.page, block: kit.views.first.block),
    );
    await tester.pumpAndSettle();
    expectNone(find.byKey(const Key('row menu')));
  });
}
