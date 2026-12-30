import 'dart:async';

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/menu.dart';
import 'package:liquid/src/rust/api/automation.dart';
import 'package:liquid/src/rust/api/chart.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/rust/third_party/liquid_core.dart';
import 'package:liquid/src/workspace/table_tabs.dart';

import 'core_kit.dart';
import 'focus_kit.dart';

void main() {
  final kit = CoreKit();

  final rows = expenseRows;

  final sortButton = find.byKey(const Key('table sort'));

  final filterButton = find.byKey(const Key('table filter'));

  final filterField = find.byKey(const Key('filter field'));

  final filterValue = find.byKey(const Key('filter value'));

  List<BridgeView> viewsOf(String block) => kit.core
      .viewsOf(kit.page)
      .where((shown) => shown.block == block)
      .toList();

  BridgeView view() =>
      kit.core.viewsOf(kit.page).firstWhere((view) => view.kind == .database);

  Future<String> showTwoViews(WidgetTester tester) async {
    await kit.show(tester, [TablePart(rows)]);
    final table = view().block;
    await kit.workspace.apply(
      mutation(
        .addTableView,
        page: kit.page,
        block: table,
        text: 'Big costs',
        tabs: [tabOf(.table, name: 'By amount')],
      ),
    );
    return table;
  }

  List<String> names(WidgetTester tester) {
    final shown = {
      for (final name in ['Groceries', 'Electricity', 'Rent'])
        if (kit.inTable(find.text(name)).evaluate().isNotEmpty)
          name: tester.getTopLeft(kit.inTable(find.text(name)).first).dy,
    };
    return shown.keys.toList()..sort((a, b) => shown[a]!.compareTo(shown[b]!));
  }

  Future<void> deleteView(WidgetTester tester) async {
    await tap(tester, find.byKey(const Key('view actions')));
    await tap(tester, find.text('Delete View…'));
  }

  Future<void> comeBackWithout(List<String> tables) async {
    final shown = view().id;
    await kit.workspace.apply(
      mutation(.removeView, page: kit.page, view: shown),
    );
    for (final table in tables) {
      await kit.workspace.apply(mutation(.deleteTable, block: table));
    }
    kit.core.showWithoutTable(kit.page, shown);
    kit.core.applied.clear();
  }

  testWidgets('only the entry that deletes is red in a View’s menu', (
    tester,
  ) async {
    await kit.show(tester, [TablePart(rows)]);
    await tap(tester, find.byKey(const Key('view actions')));
    final red = tester
        .widget<Menu>(find.byType(Menu))
        .entries
        .whereType<MenuRow>()
        .where((row) => row.danger);
    expect(red.map((row) => row.label), ['Delete View…']);
  });

  void addDependents(String table) {
    final chart = kit.change(mutation(.addChartBlock, page: kit.page));
    kit.change(
      mutation(
        .setChart,
        page: kit.page,
        block: chart.block,
        chart: BridgeChartSetup(
          kind: .bar,
          table: table,
          group: kit.id('category'),
          value: .count,
        ),
      ),
    );
    kit.renameView(chart, 'Spending');
    final left = kit.change(mutation(.addCalculationBlock, page: kit.page));
    kit.change(
      mutation(
        .addLine,
        page: kit.page,
        block: left.block,
        lineSetup: LineSetup(
          label: 'Spent',
          formula: 'SUM({$table.${kit.id('amount')}})',
          style: .plain,
        ),
      ),
    );
    kit.renameView(left, 'Left');
    final summaries = kit.change(
      mutation(.createTable, area: kit.core.areas.single.id, text: 'Months'),
    );
    for (final (name, step) in [
      ('Flag', const BridgeStep(kind: .notify, cells: [], message: 'Large')),
      (
        'Summary',
        BridgeStep(kind: .addRow, table: summaries.block, cells: const []),
      ),
    ]) {
      kit.change(
        mutation(
          .createAutomation,
          automationSetup: BridgeAutomationSetup(
            name: name,
            trigger: BridgeTrigger(kind: .rowAdded, table: table),
            conditions: const [],
            steps: [step],
          ),
        ),
      );
    }
  }

  Finder shows(String control, String text) =>
      inside(find.byKey(Key(control)), find.text(text));

  Finder menuText(String text) =>
      inside(find.byKey(const Key('table query menu')), find.text(text));

  Future<void> typeValue(WidgetTester tester, String text) async {
    await tester.enterText(filterValue, text);
    await tester.testTextInput.receiveAction(.done);
    await tester.pumpAndSettle();
  }

  Future<void> openNewFilter(WidgetTester tester) async {
    await tap(tester, filterButton);
    await tap(tester, menuText('Add a filter'));
  }

  Future<void> filterBy(WidgetTester tester, String field, String value) async {
    await openNewFilter(tester);
    await tap(tester, filterField);
    await tap(tester, menuText(field));
    await tap(tester, menuText(value));
  }

  Finder tab(String name) => inside(find.byType(TabStrip), find.text(name));

  Future<String> addTab(BridgeTab tab) async {
    final added = await kit.workspace.apply(
      mutation(
        .addTab,
        page: kit.page,
        view: view().id,
        after: view().tabs.last.id,
        tabs: [tab],
      ),
    );
    return added.tab!;
  }

  Future<void> release(WidgetTester tester, {int refused = 0}) async {
    kit.core.refuseNext = refused;
    kit.core.gate!.complete();
    kit.core.gate = null;
    await tester.pumpAndSettle();
  }

  Future<void> holdFilters(WidgetTester tester) async {
    await kit.show(tester, [TablePart(expenses)]);
    kit.retab(
      (tab) => copiedTab(
        tab,
        filters: [
          for (final field in ['name', 'date', 'paid'])
            BridgeFilter(field: kit.id(field), matches: .notEmpty),
        ],
      ),
    );
    await tester.pumpAndSettle();
    kit.core.gate = Completer();
    await tap(tester, find.byKey(const Key('table filter')));
    for (var at = 0; at < 2; at++) {
      await tap(tester, find.byKey(const Key('remove filter 0')));
    }
  }

  Iterable<String> filtered() =>
      view().tabs.single.filters.map((filter) => filter.field);

  for (final button in ['Delete View', 'Delete View…']) {
    testWidgets('a View whose Table was deleted says so and goes with '
        '“$button”', (tester) async {
      await kit.show(tester, [TablePart(rows)]);
      final shown = view();
      await comeBackWithout([shown.block]);
      await tester.pumpAndSettle();
      expectOne(find.text('This Table was deleted.'));
      if (button == 'Delete View…') {
        await deleteView(tester);
      } else {
        await tap(tester, find.text(button));
      }
      expect(kit.applied(.removeView).single.view, shown.id);
      expectNone(find.text('This Table was deleted.'));
    });
  }

  testWidgets('Delete View… opens at once and asks about the last View when '
      'the Table answers', (tester) async {
    await kit.show(tester, [TablePart(rows)]);
    kit.core.deferReads(.tableViews);
    await tap(tester, find.byKey(const Key('view actions')));
    await tester.tap(find.text('Delete View…'));
    await tester.pump();
    expectOne(find.textContaining('Delete the View'));
    expectNone(find.text('Delete the last View of “Expenses”?'));
    kit.core.resumeReads();
    await tester.pumpAndSettle();
    expectOne(find.text('Delete the last View of “Expenses”?'));
  });

  testWidgets('dismissing Delete View… on a View that is not the last while it '
      'loads keeps the View', (tester) async {
    await kit.show(tester, [TablePart(rows)]);
    final table = view().block;
    await kit.workspace.apply(
      mutation(
        .addTableView,
        page: kit.page,
        block: table,
        text: 'Big costs',
        tabs: [tabOf(.table, name: 'By amount')],
      ),
    );
    kit.core.deferReads(.tableViews);
    await tap(tester, find.byKey(const Key('view actions')));
    await tester.tap(find.text('Delete View…'));
    await tester.pump();
    await key(tester, .escape);
    kit.core.resumeReads();
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('view actions')), findsNWidgets(2));
    expect(viewsOf(table), hasLength(2));
  });

  testWidgets('Delete View… on a View that is not the last keeps the Table', (
    tester,
  ) async {
    final table = await showTwoViews(tester);
    await deleteView(tester);
    expect(viewsOf(table), hasLength(1));
    expect(kit.core.tables.map((table) => table.id), [table]);
  });

  testWidgets('the last View lists what deleting the Table too takes or '
      'changes', (tester) async {
    await kit.show(tester, [TablePart(rows)]);
    final table = view().block;
    addDependents(table);
    await deleteView(tester);
    expectOne(find.text('Deleting the Table also removes or changes:'));
    expectOne(find.text('Chart “Spending”, shows no data'));
    expectOne(find.text('Calculation “Left”, shows an error'));
    expectOne(find.text('Automation “Flag”, deleted'));
    expectOne(find.text('Automation “Summary”, turned off, needs attention'));
    await tap(tester, find.text('Delete View'));
    expect(kit.core.tables.map((table) => table.id), contains(table));
  });

  testWidgets('a sort is kept on the View and orders the rows', (tester) async {
    await kit.show(tester, [TablePart(rows)]);
    await tap(tester, sortButton);
    await tap(tester, menuText('Amount'));
    expect(view().tabs.first.sorts, [
      BridgeSort(field: kit.id('amount'), descending: false),
    ]);
    expect(names(tester), ['Groceries', 'Electricity', 'Rent']);
    await tap(tester, menuText('Amount'));
    expect(view().tabs.first.sorts.firstOrNull?.descending, isTrue);
    expect(names(tester), ['Rent', 'Electricity', 'Groceries']);
    expectOne(shows('table sort', 'Amount, descending'));
    await tap(tester, find.byKey(const Key('remove sort 0')));
    expect(view().tabs.first.sorts, isEmpty);
    expectOne(shows('table sort', 'Sort'));
  });

  testWidgets('several filters must all hold, and each one can be removed', (
    tester,
  ) async {
    await kit.show(tester, [TablePart(rows)]);
    await filterBy(tester, 'Category', 'Home');
    await tap(tester, menuText('All filters'));
    await tap(tester, menuText('Add a filter'));
    await tap(tester, filterField);
    await tap(tester, menuText('Name').last);
    await typeValue(tester, 'ren');
    expect(view().tabs.first.filters, hasLength(2));
    expect(names(tester), ['Rent']);
    expectOne(find.text('2 filters'));
    await tap(tester, menuText('All filters'));
    await tap(tester, find.byKey(const Key('remove filter 0')));
    expect(view().tabs.first.filters, hasLength(1));
    expect(names(tester), ['Rent']);
  });

  testWidgets('a number that is none is not written', (tester) async {
    await kit.show(tester, [TablePart(rows)]);
    await openNewFilter(tester);
    await tap(tester, filterField);
    await tap(tester, menuText('Amount'));
    await typeValue(tester, 'abc');
    expect(view().tabs.first.filters, isEmpty);
    await typeValue(tester, '96');
    expect(names(tester), ['Electricity']);
  });

  testWidgets('an emptied value removes the filter and refuses nothing', (
    tester,
  ) async {
    await kit.show(tester, [TablePart(rows)]);
    await openNewFilter(tester);
    await tester.testTextInput.receiveAction(.done);
    await tester.pumpAndSettle();
    expectNone(find.textContaining('This is not'));
    await typeValue(tester, 'ren');
    expect(view().tabs.first.filters, isNotEmpty);
    await typeValue(tester, '');
    expect(view().tabs.first.filters, isEmpty);
  });

  testWidgets('leaving a change unfinished keeps the filter', (tester) async {
    await kit.show(tester, [TablePart(rows)]);
    await openNewFilter(tester);
    final match = find.byKey(const Key('filter match'));
    await tap(tester, match);
    await tap(tester, menuText('is empty'));
    await tap(tester, match);
    await tap(tester, menuText('contains'));
    await tester.tapAt(.zero);
    await tester.pumpAndSettle();
    expect(view().tabs.first.filters.firstOrNull?.matches, BridgeMatch.empty);
  });

  testWidgets('a new tab is remembered, deleted as chosen and keeps its name '
      'on Escape', (tester) async {
    Finder tab(String name) => inside(find.byType(TabStrip), find.text(name));
    await kit.show(tester, [TablePart(expenses)]);
    await tap(tester, find.byKey(const Key('add tab')));
    await tap(tester, menuText('Board'));
    expect(kit.core.remembered('tab/${view().id}'), view().tabs.last.id);
    await tap(tester, tab('Board'), buttons: kSecondaryButton);
    await tap(tester, menuText('Delete tab'));
    expect(view().tabs.map((tab) => tab.name), ['Table']);
    await tap(tester, tab('Table'));
    await tap(tester, menuText('Rename'));
    await tester.enterText(find.byKey(const Key('tab name')), 'Discarded');
    await key(tester, .escape);
    expect(view().tabs.single.name, 'Table');
  });

  testWidgets('Group sets the group, and a setting made after ungrouping a '
      'folded View is kept', (tester) async {
    await kit.show(tester, [TablePart(expenses)]);
    Future<void> group(String choice) async {
      await tap(tester, find.byKey(const Key('table group')));
      await tap(tester, menuText(choice));
    }

    await group('Category');
    expect(view().tabs.single.group, kit.id('category'));
    final sub = find.byKey(const Key('table sub-group'));
    await tap(tester, sub);
    expectNone(menuText('Category'));
    await tap(tester, menuText('Paid'));
    expect(view().tabs.single.subGroup, kit.id('paid'));
    await tap(tester, sub);
    await tap(tester, menuText('None'));
    expect(view().tabs.single.subGroup, isNull);
    await tap(tester, find.byKey(const Key('fold group')).first);
    final gate = kit.core.gate = Completer();
    await group('None');
    await tap(tester, sortButton);
    await tap(tester, menuText('Amount'));
    kit.core.gate = null;
    gate.complete();
    await tester.pumpAndSettle();
    expect(view().tabs.single.sorts.single.field, kit.id('amount'));
  });

  testWidgets('a tab dragged onto another takes its place', (tester) async {
    await kit.show(tester, [TablePart(expenses)]);
    await addTab(tabOf(.board, name: 'Board'));
    await tester.pumpAndSettle();
    final first = view().tabs.first.id;
    await tester.timedDrag(
      tab('Board'),
      tester.getCenter(tab('Table')) - tester.getCenter(tab('Board')),
      const Duration(milliseconds: 300),
    );
    await tester.pumpAndSettle();
    final moved = kit.applied(.moveTab).single;
    expect(moved.after, isNull);
    expect(view().tabs.last.id, first);
  });

  testWidgets('a filter added elsewhere survives a removal that waits', (
    tester,
  ) async {
    await holdFilters(tester);
    kit.retab(
      (tab) => copiedTab(
        tab,
        filters: [
          BridgeFilter(field: kit.id('amount'), matches: .notEmpty),
          ...tab.filters,
        ],
      ),
    );
    await release(tester, refused: 1);
    expect(filtered(), ['amount', 'name', 'date', 'paid'].map(kit.id));
  });

  testWidgets('a View whose Tables were all deleted can be deleted', (
    tester,
  ) async {
    await kit.show(tester, [TablePart(rows), TablePart(rows)]);
    final tables = [
      for (final shown in kit.core.viewsOf(kit.page))
        if (shown.kind == .database) shown.block,
    ];
    await kit.workspace.apply(
      mutation(.setViewTables, page: kit.page, view: view().id, tables: tables),
    );
    final shown = view();
    await comeBackWithout(tables);
    await tester.pumpAndSettle();
    await tap(tester, find.text('Delete View'));
    expect(kit.applied(.removeView).single.view, shown.id);
  });

  testWidgets('Delete the filter removes it', (tester) async {
    await kit.show(tester, [TablePart(rows)]);
    await filterBy(tester, 'Category', 'Home');
    await tap(tester, menuText('Delete the filter'));
    expect(view().tabs.first.filters, isEmpty);
  });

  testWidgets('a searched Table still counts all its rows', (tester) async {
    await kit.show(tester, [TablePart(rows)]);
    await tap(tester, find.byKey(const Key('table search')));
    await tester.enterText(find.byKey(const Key('table search field')), 'hom');
    await tester.pump(const Duration(milliseconds: 200));
    await tester.pumpAndSettle();
    expectOne(kit.inTable(find.text('2 of 3 rows')));
  });
}
