import 'dart:async';

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/automation.dart';
import 'package:liquid/src/rust/api/chart.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/rust/third_party/liquid_core.dart';
import 'package:liquid/src/workspace/same_content.dart';
import 'package:liquid/src/workspace/table_tabs.dart';

import 'condition_kit.dart';
import 'core_kit.dart';
import 'focus_kit.dart';

void main() {
  final kit = CoreKit();

  final rows = expenseRows;

  final sortButton = find.byKey(const Key('table sort'));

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
      await removeCondition(tester, 0);
    }
  }

  Iterable<String> filtered() =>
      view().tabs.single.filters.map((filter) => filter.field);

  for (final add in [true, false]) {
    testWidgets(
      'focus returns to the clicked ${add ? 'add tab' : 'filter'} button',
      (tester) async {
        await kit.show(tester, [TablePart(expenses)]);
        await tap(tester, keyed('page-title'));
        final button = keyed(add ? 'add tab' : 'table filter');
        await tap(tester, button);
        if (add) {
          await tap(tester, menuText('Board'));
        } else {
          await key(tester, .escape);
        }
        await key(tester, .enter);
        expectOne(keyed(add ? 'table query menu' : 'conditions'));
      },
    );
  }
  testWidgets('adding a Board preserves keyboard focus', (tester) async {
    await kit.show(tester, [TablePart(expenses)]);
    await tabTo(tester, keyed('add tab'));
    await key(tester, .enter);
    await tap(tester, menuText('Board'));
    await key(tester, .enter);
    expectOne(keyed('table query menu'));
  });
  testWidgets('new Board tabs get distinct default names', (tester) async {
    await kit.show(tester, [TablePart(expenses)]);
    for (var i = 0; i < 2; i++) {
      await tap(tester, keyed('add tab'));
      await tap(tester, menuText('Board'));
    }
    expect(view().tabs.map((tab) => tab.name), ['Table', 'Board', 'Board 2']);
  });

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

  testWidgets(
    'removing the last View keeps its Table and Undo restores the View',
    (tester) async {
      await kit.show(tester, [TablePart(rows)]);
      final table = view().block;
      await deleteView(tester);
      expect(viewsOf(table), isEmpty);
      expect(kit.core.tables.single.id, table);
      await kit.workspace.undo();
      await tester.pumpAndSettle();
      expect(viewsOf(table), hasLength(1));
    },
  );

  testWidgets('Delete View… on a View that is not the last keeps the Table', (
    tester,
  ) async {
    final table = await showTwoViews(tester);
    await deleteView(tester);
    expect(viewsOf(table), hasLength(1));
    expect(kit.core.tables.map((table) => table.id), [table]);
  });

  testWidgets(
    'dismissing Delete Table while checking its uses keeps the Table',
    (tester) async {
      await kit.show(tester, [TablePart(rows)]);
      final table = view().block;
      kit.workspace.openTable(table);
      await tester.pumpAndSettle();
      kit.core.deferReads(.tablesTaken);
      await tap(tester, find.byKey(const Key('table actions')));
      await tester.tap(find.text('Move to Trash'));
      await tester.pump();
      expectOne(find.text('Move the Table “Expenses” to Trash?'));
      await key(tester, .escape);
      kit.core.resumeReads();
      await tester.pumpAndSettle();
      expect(kit.core.tables.single.id, table);
      await tap(tester, find.byKey(const Key('table actions')));
      await tap(tester, find.text('Move to Trash'));
      expect(kit.core.tables, isEmpty);
      await kit.workspace.undo();
      await tester.pumpAndSettle();
      expect(viewsOf(table), hasLength(1));
    },
  );

  testWidgets('deleting the Table lists what it takes or '
      'changes', (tester) async {
    await kit.show(tester, [TablePart(rows)]);
    final table = view().block;
    addDependents(table);
    kit.core.addApp(kit.page, 'Budget', connections: ['costs']);
    kit.change(
      mutation(
        .bindAppConnection,
        page: kit.page,
        block: kit.core.apps.single.id,
        text: 'costs',
        table: table,
      ),
    );
    kit.workspace.openTable(table);
    await tester.pumpAndSettle();
    await tap(tester, find.byKey(const Key('table actions')));
    await tap(tester, find.text('Move to Trash'));
    expectOne(mentioning(['Deleting', 'Table', 'removes or changes']));
    expectOne(mentioning(['App', 'Budget']));
    expectOne(find.text('Chart “Spending”, shows no data'));
    expectOne(find.text('Calculation “Left”, shows an error'));
    expectOne(find.text('Automation “Flag”, deleted'));
    expectOne(mentioning(['Summary', 'turned off', 'needs attention']));
    await tap(tester, find.text('Cancel'));
    expect(kit.core.tables.map((table) => table.id), contains(table));
    kit.change(mutation(.deleteTable, block: table));
    await tester.pumpAndSettle();
    await tap(tester, find.byTooltip('Trash'));
    await tap(tester, find.text('Expenses').first);
    await tap(tester, find.text('Delete for good…'));
    for (final name in ['Budget', 'Spending', 'Left']) {
      expectOne(mentioning(['Expenses', name]));
    }
    await tap(tester, find.text('Cancel'));
  });

  testWidgets('New under a matching formula filter', (tester) async {
    await kit.show(tester, [
      TablePart(
        expenseRows,
        fields: [
          ...expenseFields,
          const BridgeField(
            id: 'one',
            name: 'One',
            kind: .formula,
            options: [],
            formula: '1',
          ),
        ],
      ),
    ]);
    kit.retab(
      (tab) => copiedTab(
        tab,
        filters: [
          BridgeFilter(
            field: kit.id('one'),
            matches: .is_,
            value: cell(.number, number: 1),
          ),
        ],
      ),
    );
    await tester.pumpAndSettle();
    expectOne(find.text('Rent'));
    await tap(tester, find.text('New').last);
    expect(kit.core.rowsOf(view().block), hasLength(4));
  });

  testWidgets('an empty filtered Table offers to clear its filters', (
    tester,
  ) async {
    await kit.show(tester, [TablePart(rows)]);
    kit.retab(
      (tab) => copiedTab(
        tab,
        filters: [BridgeFilter(field: kit.id('name'), matches: .empty)],
      ),
    );
    await tester.pumpAndSettle();
    await tapText(tester, 'Clear filters for everyone');
    expect(names(tester), ['Groceries', 'Electricity', 'Rent']);
  });

  testWidgets(
    'clearing Linked from keeps local search and sort off the saved tab',
    (tester) async {
      await kit.show(tester, [TablePart(rows)]);
      final name = kit.id('name');
      kit.retab(
        (tab) => copiedTab(
          tab,
          filters: [BridgeFilter(field: name, matches: .empty)],
        ),
      );
      await tester.pumpAndSettle();
      final saved = view();
      kit.workspace.openTable(
        saved.block,
        filter: BridgeFilter(
          field: name,
          matches: .is_,
          value: cell(.text, text: 'Groceries'),
        ),
      );
      await tester.pumpAndSettle();
      expect(names(tester), ['Groceries']);
      await tap(tester, find.text('Amount'));
      final search = find.byKey(const Key('table search field'));
      await tester.enterText(search, 'e');
      await tester.pump(const Duration(milliseconds: 200));
      await tester.pumpAndSettle();
      await tap(tester, find.byKey(const Key('table filter')));
      await tap(tester, find.byTooltip('Remove'));
      expect(tester.widget<TextField>(search).controller!.text, 'e');
      expect(names(tester), ['Groceries', 'Electricity', 'Rent']);
      expect(sameContent(view().tabs, saved.tabs), isTrue);
      kit.workspace.openTable(saved.block);
      await tester.pumpAndSettle();
      expectNone(find.text('Groceries'));
    },
  );

  for (final layout in [BridgeLayout.table, BridgeLayout.list]) {
    testWidgets('a found row opens a $layout tab or explains the filter', (
      tester,
    ) async {
      await kit.show(tester, [TablePart(rows)]);
      kit.retab(
        (tab) => copiedTab(
          tab,
          filters: [BridgeFilter(field: kit.id('name'), matches: .empty)],
        ),
      );
      await tester.pumpAndSettle();
      final table = view().block;
      final row = kit.id('r1');
      final back = kit.workspace.open.value;
      final saved = view().tabs;
      VoidCallback? showRow;
      var active = false;
      kit.workspace.notify = (_, text, {undo, open, openLabel, until}) {
        if (open == null) return;
        showRow = open;
        active = true;
        until?.then((_) => active = false);
      };
      kit.workspace.openTable(table, row: row);
      await tester.pumpAndSettle();
      expect(active, isTrue);
      showRow!();
      await tester.pumpAndSettle();
      expect(kit.workspace.open.value?.rowOf, table);
      expect(kit.workspace.open.value?.row, row);
      expect(active, isFalse);
      expect(sameContent(view().tabs, saved), isTrue);
      kit.workspace.open.value = back;
      await tester.pumpAndSettle();
      await kit.workspace.apply(
        mutation(
          .addTab,
          page: kit.page,
          view: view().id,
          after: view().tabs.first.id,
          tabs: [tabOf(layout, name: 'All')],
        ),
      );
      await tester.pumpAndSettle();
      showRow = null;
      kit.workspace.open.value = null;
      await tester.pumpAndSettle();
      kit.workspace.openTable(table, row: row);
      await tester.pumpAndSettle();
      expect(showRow, isNull);
      expectOne(find.text('Groceries'));
    });
  }

  testWidgets(
    'the Table shares its parent View and keeps its tabs after removal',
    (tester) async {
      await kit.show(tester, [TablePart(rows)]);
      final shown = view();
      final table = shown.block;
      await kit.workspace.apply(
        mutation(
          .addTab,
          page: kit.page,
          view: shown.id,
          after: shown.tabs.first.id,
          tabs: [tabOf(.table, name: 'By amount')],
        ),
      );
      kit.workspace.openTable(table);
      await tester.pumpAndSettle();
      await tap(tester, find.text('By amount'));
      await tap(tester, sortButton);
      await tap(tester, menuText('Amount'));
      await key(tester, .escape);
      expect(view().tabs.last.sorts.single.field, kit.id('amount'));
      await kit.workspace.apply(
        mutation(.removeView, page: kit.page, view: shown.id),
      );
      await tester.pumpAndSettle();
      await tap(tester, find.text('By amount'));
      expect(names(tester), ['Groceries', 'Electricity', 'Rent']);
      await tap(tester, sortButton);
      await tap(tester, menuText('Amount'));
      await key(tester, .escape);
      expect(names(tester), ['Rent', 'Electricity', 'Groceries']);
      await kit.workspace.undo();
      await tester.pumpAndSettle();
      expect(names(tester), ['Groceries', 'Electricity', 'Rent']);
      await kit.workspace.undo();
      await tester.pumpAndSettle();
      expect(view().tabs.last.sorts.single.descending, isFalse);
    },
  );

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
    await tabTo(tester, keyed('remove sort 0'));
    await key(tester, .space);
    expect(view().tabs.first.sorts, isEmpty);
    expectOne(shows('table sort', 'Sort'));
  });

  testWidgets('rename a View tab at double text size in a narrow Page', (
    tester,
  ) async {
    await kit.show(tester, [TablePart(expenses)]);
    await tap(tester, inside(find.byType(TabStrip), find.text('Table')));
    await tap(tester, menuText('Rename'));
    tester.platformDispatcher.textScaleFactorTestValue = 2;
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
    await tester.binding.setSurfaceSize(const Size(330, 700));
    await tester.pumpAndSettle();
    await tester.enterText(keyed('tab name'), 'Expenses');
    await kit.workspace.drain();
    expect(view().tabs.single.name, 'Expenses');
  });

  testWidgets('a new tab is remembered, deleted as chosen and keeps its name '
      'on Escape', (tester) async {
    Finder tab(String name) => inside(find.byType(TabStrip), find.text(name));
    await kit.show(tester, [TablePart(expenses)]);
    await tabTo(tester, keyed('add tab'));
    await key(tester, .enter);
    await tap(tester, menuText('Board'));
    expect(kit.core.remembered('tab/${view().id}'), view().tabs.last.id);
    await tap(tester, tab('Board'), buttons: kSecondaryButton);
    await tap(tester, menuText('Delete tab'));
    expect(view().tabs.map((tab) => tab.name), ['Table']);
    await tap(tester, tab('Table'));
    await tap(tester, menuText('Rename'));
    await tester.enterText(find.byKey(const Key('tab name')), 'Discarded');
    tester.testTextInput.updateEditingValue(
      const TextEditingValue(
        text: 'Discarded',
        selection: .collapsed(offset: 9),
        composing: TextRange(start: 0, end: 9),
      ),
    );
    await key(tester, .escape);
    expectOne(find.byKey(const Key('tab name')));
    await tester.enterText(find.byKey(const Key('tab name')), 'Discarded');
    await key(tester, .escape);
    expect(view().tabs.single.name, 'Table');
    await tap(tester, tab('Table'));
    await tap(tester, menuText('Rename'));
    await tester.enterText(keyed('tab name'), 'Expenses');
    await kit.workspace.drain();
    expect(view().tabs.single.name, 'Expenses');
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
    await tester.binding.setSurfaceSize(const Size(400, 360));
    await tester.pumpAndSettle();
    expectOne(sub);
    await tester.binding.setSurfaceSize(const Size(1400, 900));
    await tester.pumpAndSettle();
    await tap(tester, sub);
    await tap(tester, menuText('None'));
    expect(view().tabs.single.subGroup, isNull);
    await tap(tester, find.byKey(const Key('fold group')).first);
    final gate = kit.core.gate = Completer();
    await group('None');
    await tap(tester, sortButton);
    await tap(tester, menuText('Amount'));
    kit.core.gate = null;
    await letArrive(tester, gate);
    expect(view().tabs.single.sorts.single.field, kit.id('amount'));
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
}
