import 'dart:async';

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:liquid/src/controls.dart' show InkButton;
import 'package:liquid/src/agent/layout_settings.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/workspace/workspace_state.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/workspace/explorer.dart';
import 'package:liquid/src/workspace/table_page.dart';

import 'core_kit.dart';
import 'focus_kit.dart';

void main() {
  final kit = CoreKit();

  final rows = expenseRows;

  Finder inSidebar(Finder finder) => inside(find.byType(Explorer), finder);
  Finder onTablePage(Finder finder) => inside(find.byType(TablePage), finder);

  testWidgets('Tables filters the Library and Escape reveals the open Table', (
    tester,
  ) async {
    await kit.show(tester, [TablePart(rows)]);
    await kit.workspace.rename(kit.page, 'Trip');
    await tester.pumpAndSettle();
    final tables = inSidebar(find.text('Tables'));
    await tap(tester, tables);
    expectOne(inSidebar(find.text('Trip')));
    final expenses = inSidebar(find.text('Expenses'));
    await tap(tester, expenses);
    await tabTo(
      tester,
      find.ancestor(of: expenses, matching: find.byType(InkButton)).first,
    );
    await tester.sendKeyEvent(.escape);
    await tester.pumpAndSettle();
    expect(
      tester.getTopLeft(expenses).dx,
      greaterThan(tester.getTopLeft(inSidebar(find.text('Trip'))).dx),
    );
    await key(tester, .arrowLeft);
    await key(tester, .arrowLeft);
    expectNone(expenses);
    final area = kit.core.areas.single.id;
    final second = (await kit.workspace.apply(
      mutation(.createPage, area: area, text: 'Second'),
    )).page!;
    await kit.workspace.moveEntry(kit.page, after: second);
    await tester.pumpAndSettle();
    expectNone(expenses);
    await key(tester, .arrowRight);
    expectOne(expenses);
    await key(tester, .arrowDown);
    await chord(tester, .shiftLeft, .f10);
    expectOne(find.text('Move to Trash'));
    await key(tester, .escape);
    kit.workspace.toggleFold(area);
    await kit.workspace.apply(mutation(.createPage, area: area, text: 'Third'));
    await tester.pumpAndSettle();
    expectNone(inSidebar(find.text('Trip')));
  });

  testWidgets(
    'the sidebar edge moves by keyboard and drag and keeps its limits',
    (tester) async {
      final layout = LayoutSettingsController();
      await kit.show(tester, [TablePart(rows)], layout: layout);
      final edge = find.bySemanticsLabel('Sidebar width');
      await tabTo(tester, edge);
      await key(tester, .arrowLeft);
      expect(layout.value.toJson()['width'], 236);
      await tester.drag(edge, const Offset(300, 0));
      await tester.pumpAndSettle();
      expect(
        LayoutSettings.fromJson(layout.value.toJson()).toJson()['width'],
        400,
      );
    },
  );

  testWidgets(
    'deleting a Page names its Tables and leaves the other View for Undo',
    (tester) async {
      await kit.show(tester, [TablePart(rows)]);
      final state = kit.workspace;
      final table = kit.core.tables.single.id;
      final other = (await state.apply(
        mutation(.createPage, area: kit.core.areas.single.id, text: 'Budget'),
      )).page!;
      await state.apply(
        mutation(.addTableView, page: other, block: table, text: 'Elsewhere'),
      );
      state.open.value = OpenPage(kit.core.areas.single.id, other);
      await tester.pumpAndSettle();
      await tester.tap(
        inSidebar(find.text('Untitled')),
        buttons: kSecondaryButton,
      );
      await tester.pumpAndSettle();
      await tap(tester, find.text('Move to Trash'));
      expectOne(find.textContaining('Expenses goes with it, with 3 rows'));
      expectOne(find.textContaining('Budget shows it'));
      await state.apply(
        mutation(.addDatabaseBlock, page: kit.page, text: 'Payroll'),
      );
      await tester.pumpAndSettle();
      await tap(tester, find.widgetWithText(InkWell, 'Move to Trash'));
      expectOne(find.textContaining('Payroll goes with it'));
      expect(kit.core.tables, hasLength(2));
      await state.moveEntry(kit.page, after: other);
      await state.apply(
        mutation(.addRow, block: kit.core.tables.first.id, last: true),
      );
      await tester.pumpAndSettle();
      await tap(tester, find.widgetWithText(InkWell, 'Move to Trash'));
      expectOne(find.text('This Table was deleted.'));
      expect(state.problem.value, isNull);
      await state.undo();
      await tester.pumpAndSettle();
      expectOne(find.text('Groceries'));
    },
  );

  testWidgets('on a Table\'s page, sorting is saved and search is local', (
    tester,
  ) async {
    await kit.show(tester, [TablePart(rows)]);
    await tap(tester, inSidebar(find.text('Tables')));
    await tap(tester, inSidebar(find.text('Expenses')));
    final written = kit.core.applied.length;
    await tap(tester, onTablePage(find.text('Amount')));
    expect(
      tester.getTopLeft(onTablePage(find.text('Groceries'))).dy,
      lessThan(tester.getTopLeft(onTablePage(find.text('Rent'))).dy),
    );
    await tester.enterText(find.byKey(const Key('table search field')), 'rent');
    await tester.pump(const Duration(milliseconds: 200));
    await tester.pumpAndSettle();
    expectNone(onTablePage(find.text('Groceries')));
    expectOne(onTablePage(find.text('1 of 3 rows')));
    expect(kit.core.applied.length, written + 1);
    expect(kit.core.applied.last.kind, BridgeMutationKind.setTab);

    await tester.binding.setSurfaceSize(const Size(400, 360));
    await tester.pumpAndSettle();
    final search = find.byKey(const Key('table search field'));
    expect(tester.widget<TextField>(search).controller!.text, 'rent');
    await tap(tester, search);
    await key(tester, .escape);
    expectNone(search);
    expectOne(find.byKey(const Key('table filter')));
    await tap(tester, find.byKey(const Key('table search')));
    expectOne(search);
  });

  testWidgets('Move to Trash asks, deletes, and goes back', (tester) async {
    await kit.show(tester, [TablePart(rows)]);
    await tap(tester, inSidebar(find.text('Tables')));
    final expenses = inSidebar(find.text('Expenses'));
    await tabTo(
      tester,
      find.ancestor(of: expenses, matching: find.byType(InkButton)).first,
    );
    await key(tester, .contextMenu);
    await tap(tester, find.text('Move to…'));
    await key(tester, .enter);
    await tap(tester, inSidebar(find.text('Tables')));
    await tap(tester, expenses);
    await tap(tester, find.byKey(const Key('table actions')));
    await tap(tester, find.text('Move to Trash'));
    expectOne(find.text('Move the Table “Expenses” to Trash?'));
    expectTextWith('Its 3 rows go with it');
    expectTextWith('Untitled shows it');
    await tap(tester, find.text('Cancel'));
    expect(kit.core.tables, hasLength(1));
    await tap(tester, find.byKey(const Key('table actions')));
    await tap(tester, find.text('Move to Trash'));
    await tap(tester, find.widgetWithText(InkWell, 'Move to Trash'));
    expect(kit.core.tables, isEmpty);
    expect(kit.workspace.open.value?.page, kit.page);

    kit.core.gate = Completer<void>();
    kit.core.gatedKinds = {.createTable};
    await hoverTap(tester, find.byTooltip('Add to Area').first);
    await tap(tester, find.text('New Table'));
    expectNone(find.textContaining('could not read the Workspace'));
    await letArrive(tester, kit.core.gate!);
    expect(kit.workspace.open.value?.table, kit.core.tables.single.id);
  });
}
