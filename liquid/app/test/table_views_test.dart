import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'fake_workspace.dart';
import 'focus_kit.dart';
import 'page_kit.dart';

void main() {
  final kit = PageKit();

  final rows = expenseRows;

  List<String> names(WidgetTester tester) {
    final shown = {
      for (final name in ['Groceries', 'Electricity', 'Rent'])
        if (kit.inTable(find.text(name)).evaluate().isNotEmpty)
          name: tester.getTopLeft(kit.inTable(find.text(name)).first).dy,
    };
    return shown.keys.toList()..sort((a, b) => shown[a]!.compareTo(shown[b]!));
  }

  BridgeView view() => kit.fake.views[kit.page]!.firstWhere(
    (view) => view.kind == BridgeBlockKind.database,
  );

  Future<void> deleteView(WidgetTester tester) async {
    await tap(tester, find.byKey(const Key('view actions')));
    await tap(tester, find.text('Delete View…'));
  }

  testWidgets('Delete View… opens at once and asks about the last View when '
      'the Table answers', (tester) async {
    await kit.show(tester, [TablePart(rows)]);
    kit.fake.deferred = [];
    kit.fake.deferredKinds = {BridgeQueryKind.tableViews};
    await tap(tester, find.byKey(const Key('view actions')));
    await tester.tap(find.text('Delete View…'));
    await tester.pump();
    expect(find.textContaining('Delete the View'), findsOneWidget);
    expect(find.text('Delete the last View of “Expenses”?'), findsNothing);
    kit.fake.deferredKinds = {};
    for (final release in [...kit.fake.deferred!]) {
      release.complete();
    }
    await tester.pumpAndSettle();
    expect(find.text('Delete the last View of “Expenses”?'), findsOneWidget);
  });

  List<BridgeView> viewsOf(String block) =>
      kit.fake.views[kit.page]!.where((shown) => shown.block == block).toList();

  testWidgets('search narrows the rows for now and saves nothing', (
    tester,
  ) async {
    await kit.show(tester, [TablePart(rows)]);
    await tap(tester, find.byKey(const Key('table search')));
    await tester.enterText(find.byKey(const Key('table search field')), 'hom');
    await tester.pump(const Duration(milliseconds: 200));
    await tester.pumpAndSettle();
    expect(names(tester), ['Electricity', 'Rent']);
    expect(kit.inTable(find.text('2 of 3 rows')), findsOneWidget);
    expect(view().tabs.first.filters, isEmpty);
    expect(kit.applied(BridgeMutationKind.setTabFilter), isEmpty);
  });

  for (final (outcome, button, viewGone, tableGone) in [
    ('deletes only the View', 'Delete View', true, false),
    ('deletes the Table too', 'Delete Table too', true, true),
    ('cancel keeps the last View', 'Cancel', false, false),
  ]) {
    testWidgets('the last View asks first, then $outcome', (tester) async {
      await kit.show(tester, [TablePart(rows)]);
      final table = view().block;
      await deleteView(tester);
      expect(find.text('Delete the last View of “Expenses”?'), findsOneWidget);
      expect(
        find.textContaining('The Table and its 3 rows stay in Tables'),
        findsOneWidget,
      );
      await tap(tester, find.text(button));
      expect(viewsOf(table), viewGone ? isEmpty : hasLength(1));
      expect(
        kit.fake.tables.map((table) => table.id),
        tableGone ? isEmpty : [table],
      );
    });
  }

  testWidgets('Delete View… on a View that is not the last deletes only it '
      'without a question', (tester) async {
    await kit.show(tester, [TablePart(rows)]);
    final table = view().block;
    await kit.workspace.apply(
      mutation(
        BridgeMutationKind.addTableView,
        page: kit.page,
        block: table,
        text: 'Big costs',
        tabs: [tabOf(BridgeLayout.table, name: 'By amount')],
      ),
    );
    await deleteView(tester);
    expect(find.textContaining('Delete the View'), findsNothing);
    expect(find.textContaining('last View'), findsNothing);
    expect(viewsOf(table), hasLength(1));
    expect(kit.fake.tables.map((table) => table.id), [table]);
  });

  testWidgets('dismissing Delete View… on a View that is not the last while it '
      'loads keeps the View', (tester) async {
    await kit.show(tester, [TablePart(rows)]);
    final table = view().block;
    await kit.workspace.apply(
      mutation(
        BridgeMutationKind.addTableView,
        page: kit.page,
        block: table,
        text: 'Big costs',
        tabs: [tabOf(BridgeLayout.table, name: 'By amount')],
      ),
    );
    kit.fake.deferred = [];
    kit.fake.deferredKinds = {BridgeQueryKind.tableViews};
    await tap(tester, find.byKey(const Key('view actions')));
    await tester.tap(find.text('Delete View…'));
    await tester.pump();
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    kit.fake.deferredKinds = {};
    for (final release in [...kit.fake.deferred!]) {
      release.complete();
    }
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('view actions')), findsNWidgets(2));
    expect(viewsOf(table), hasLength(2));
  });

  testWidgets('the last View lists what deleting the Table too takes or '
      'changes', (tester) async {
    await kit.show(tester, [TablePart(rows)]);
    final table = view().block;
    kit.fake.dependents[table] = const [
      BridgeDependent(kind: BridgeDependentKind.chart, name: 'Spending'),
      BridgeDependent(kind: BridgeDependentKind.calculation, name: 'Left'),
      BridgeDependent(kind: BridgeDependentKind.ownAutomation, name: 'Flag'),
      BridgeDependent(
        kind: BridgeDependentKind.workspaceAutomation,
        name: 'Summary',
      ),
    ];
    await deleteView(tester);
    expect(
      find.text('Deleting the Table also removes or changes:'),
      findsOneWidget,
    );
    expect(find.text('Chart “Spending”, shows no data'), findsOneWidget);
    expect(find.text('Calculation “Left”, shows an error'), findsOneWidget);
    expect(find.text('Automation “Flag”, deleted'), findsOneWidget);
    expect(
      find.text('Automation “Summary”, turned off, needs attention'),
      findsOneWidget,
    );
  });
}
