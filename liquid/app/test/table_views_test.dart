import 'dart:async';

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/automation.dart';
import 'package:liquid/src/rust/api/calculation.dart';
import 'package:liquid/src/rust/api/chart.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:intl/intl.dart';
import 'package:liquid/src/workspace/cell_values.dart';
import 'package:liquid/src/workspace/matches.dart';
import 'package:liquid/src/workspace/table_tabs.dart';

import 'focus_kit.dart';
import 'core_kit.dart';

void main() {
  final kit = CoreKit();

  final rows = expenseRows;

  List<String> names(WidgetTester tester) {
    final shown = {
      for (final name in ['Groceries', 'Electricity', 'Rent'])
        if (kit.inTable(find.text(name)).evaluate().isNotEmpty)
          name: tester.getTopLeft(kit.inTable(find.text(name)).first).dy,
    };
    return shown.keys.toList()..sort((a, b) => shown[a]!.compareTo(shown[b]!));
  }

  BridgeView view() =>
      kit.core.viewsOf(kit.page).firstWhere((view) => view.kind == .database);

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

  testWidgets('a View whose Tables were all deleted says so', (tester) async {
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
    expectNone(find.text('The Tables of this View were deleted.'));
  });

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

  List<BridgeView> viewsOf(String block) => kit.core
      .viewsOf(kit.page)
      .where((shown) => shown.block == block)
      .toList();

  testWidgets('search narrows the rows for now and saves nothing', (
    tester,
  ) async {
    await kit.show(tester, [TablePart(rows)]);
    await tap(tester, find.byKey(const Key('table search')));
    await tester.enterText(find.byKey(const Key('table search field')), 'hom');
    await tester.pump(const Duration(milliseconds: 200));
    await tester.pumpAndSettle();
    expect(names(tester), ['Electricity', 'Rent']);
    expectOne(kit.inTable(find.text('2 of 3 rows')));
    expect(view().tabs.first.filters, isEmpty);
    expect(kit.applied(.setTabFilter), isEmpty);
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
      expectOne(find.text('Delete the last View of “Expenses”?'));
      expectOne(find.textContaining('The Table and its 3 rows stay in Tables'));
      await tap(tester, find.text(button));
      expect(viewsOf(table), viewGone ? isEmpty : hasLength(1));
      expect(
        kit.core.tables.map((table) => table.id),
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
        .addTableView,
        page: kit.page,
        block: table,
        text: 'Big costs',
        tabs: [tabOf(.table, name: 'By amount')],
      ),
    );
    await deleteView(tester);
    expectNone(find.textContaining('Delete the View'));
    expectNone(find.textContaining('last View'));
    expect(viewsOf(table), hasLength(1));
    expect(kit.core.tables.map((table) => table.id), [table]);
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
        lineSetup: BridgeLineSetup(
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
  });

  Finder shows(String control, String text) =>
      inside(find.byKey(Key(control)), find.text(text));

  Finder menuText(String text) =>
      inside(find.byKey(const Key('table query menu')), find.text(text));

  final sortButton = find.byKey(const Key('table sort'));
  final filterButton = find.byKey(const Key('table filter'));
  final filterField = find.byKey(const Key('filter field'));
  final filterValue = find.byKey(const Key('filter value'));
  final filterMatch = find.byKey(const Key('filter match'));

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

  Future<void> filterHome(WidgetTester tester) async {
    await filterBy(tester, 'Category', 'Home');
    await tester.tapAt(.zero);
    await tester.pumpAndSettle();
  }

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

  testWidgets('a filter leaves out a text and compares numbers, and says so', (
    tester,
  ) async {
    await kit.show(tester, [TablePart(rows)]);
    Future<void> compare(String field, String match, String value) async {
      await openNewFilter(tester);
      await tap(tester, filterField);
      await tap(tester, menuText(field).last);
      await tap(tester, filterMatch);
      await tap(tester, menuText(match));
      await typeValue(tester, value);
      await tester.tapAt(.zero);
      await tester.pumpAndSettle();
    }

    for (final (field, match, value, left) in [
      ('Name', 'is not', 'Rent', ['Groceries', 'Electricity']),
      ('Amount', 'is more than', '96', ['Rent']),
      ('Amount', 'is less than', '96', ['Groceries']),
      ('Amount', 'is not', '96', ['Groceries', 'Rent']),
    ]) {
      await compare(field, match, value);
      expect(names(tester), unorderedEquals(left), reason: match);
      expectOne(find.text('$field $match $value'));
      await tap(tester, filterButton);
      await tap(tester, find.byKey(const Key('remove filter 0')));
      await tester.tapAt(.zero);
      await tester.pumpAndSettle();
    }
  });

  testWidgets('a filter keeps its rows and says how many pass', (tester) async {
    await kit.show(tester, [TablePart(rows)]);
    await filterBy(tester, 'Category', 'Home');
    expect(view().tabs.first.filters.firstOrNull?.field, kit.id('category'));
    expect(view().tabs.first.filters.firstOrNull?.matches, BridgeMatch.is_);
    expect(view().tabs.first.filters.firstOrNull?.value?.text, kit.id('home'));
    expect(names(tester), ['Electricity', 'Rent']);
    expectOne(find.text('2 of 3 rows'));
    expectOne(find.text('Category is Home'));
    await tap(tester, menuText('Delete the filter'));
    expect(view().tabs.first.filters, isEmpty);
    expectOne(find.text('3 rows'));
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

  testWidgets('a formula is compared with a text only for being the same', (
    tester,
  ) async {
    await kit.show(tester, [TablePart(rows)]);
    final table = kit.views.single.block;
    final added = await kit.workspace.apply(
      mutation(.addField, block: table, text: 'Twice', fieldKind: .formula),
    );
    await kit.workspace.apply(
      mutation(
        .setFieldFormula,
        block: table,
        field: added.field,
        text: '{${kit.id('amount')}} * 2',
      ),
    );
    await tester.pumpAndSettle();
    await openNewFilter(tester);
    await tap(tester, filterField);
    await tap(tester, menuText('Twice').last);
    await tap(tester, filterMatch);
    await tap(tester, menuText('is more than'));
    await typeValue(tester, 'abc');
    expectOne(find.text('This is not a number.'));
    expect(view().tabs.first.filters, isEmpty);
  });

  test('a filter on a tick says what it lets pass', () {
    const done = BridgeField(
      id: 'done',
      name: 'Done',
      kind: .checkbox,
      options: [],
      formula: '',
    );
    for (final (match, checked, said) in const [
      (BridgeMatch.is_, true, 'Done is ticked'),
      (BridgeMatch.is_, false, 'Done is not ticked'),
      (BridgeMatch.isNot, true, 'Done is not ticked'),
      (BridgeMatch.isNot, false, 'Done is ticked'),
    ]) {
      expect(
        filterLabel(
          BridgeFilter(
            field: 'done',
            matches: match,
            value: checkedValue(checked),
          ),
          const [done],
          NumberFormat(),
          DateFormat(),
        ),
        said,
      );
    }
  });

  testWidgets('a new row takes the value the filter asks for', (tester) async {
    await kit.show(tester, [TablePart(rows)]);
    await filterHome(tester);
    await tap(tester, find.text('New'));
    expectOne(find.text('3 of 4 rows'));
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
    await tap(tester, filterMatch);
    await tap(tester, menuText('is empty'));
    expect(view().tabs.first.filters.firstOrNull?.matches, BridgeMatch.empty);
    await tap(tester, filterMatch);
    await tap(tester, menuText('contains'));
    await tester.tapAt(.zero);
    await tester.pumpAndSettle();
    expect(view().tabs.first.filters.firstOrNull?.matches, BridgeMatch.empty);
  });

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

  testWidgets('＋ adds a tab of the chosen layout, named after it', (
    tester,
  ) async {
    await kit.show(tester, [TablePart(expenses)]);
    await tap(tester, find.byKey(const Key('add tab')));
    expectOne(menuText('New tab'));
    await tap(tester, menuText('Board'));
    final added = kit.applied(.addTab).single;
    expect(added.after, view().tabs.first.id);
    expect(
      [for (final tab in added.tabs) (tab.name, tab.layout)],
      [('Board', BridgeLayout.board)],
    );
    expect(view().tabs.map((tab) => tab.name), ['Table', 'Board']);
    expect(kit.core.remembered('tab/${view().id}'), view().tabs.last.id);
  });

  testWidgets('Tab reaches the tabs and ＋, and ⏎ opens them', (tester) async {
    await kit.show(tester, [TablePart(expenses)]);
    await tabTo(tester, pressedBy(tab('Table')));
    await key(tester, .enter);
    expectOne(menuText('Rename'));
    await key(tester, .escape);
    await tabTo(tester, find.byKey(const Key('add tab')));
    await key(tester, .enter);
    expectOne(menuText('New tab'));
  });

  testWidgets('the active tab opens its menu: rename, layout, duplicate', (
    tester,
  ) async {
    await kit.show(tester, [TablePart(expenses)]);
    await tap(tester, tab('Table'));
    expect(menuText('Delete tab'), findsNothing, reason: 'the only tab');
    await tap(tester, menuText('Calendar'));
    expect(view().tabs.single.layout, BridgeLayout.calendar);
    await tap(tester, tab('Table'));
    await tap(tester, menuText('Rename'));
    await tester.enterText(find.byKey(const Key('tab name')), 'Due dates');
    await tester.testTextInput.receiveAction(.done);
    await tester.pumpAndSettle();
    expect(view().tabs.single.name, 'Due dates');
    await tap(tester, tab('Due dates'));
    await tap(tester, menuText('Rename'));
    await tester.enterText(find.byKey(const Key('tab name')), 'Discarded');
    await key(tester, .escape);
    expect(view().tabs.single.name, 'Due dates');
    await tap(tester, tab('Due dates'));
    await tap(tester, menuText('Duplicate tab'));
    expect(view().tabs.map((tab) => (tab.name, tab.layout)), [
      ('Due dates', BridgeLayout.calendar),
      ('Due dates', BridgeLayout.calendar),
    ]);
  });

  testWidgets('Delete tab removes it and shows its neighbor', (tester) async {
    await kit.show(tester, [TablePart(expenses)]);
    final board = await addTab(tabOf(.board, name: 'Board'));
    await tester.pumpAndSettle();
    await tap(tester, tab('Board'));
    await tester.tap(tab('Board'), buttons: kSecondaryButton);
    await tester.pumpAndSettle();
    await tap(tester, menuText('Delete tab'));
    expect(view().tabs.map((tab) => tab.id), isNot(contains(board)));
    expect(kit.core.remembered('tab/${view().id}'), view().tabs.single.id);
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

  testWidgets('Group sets the tab’s group from a value field', (tester) async {
    await kit.show(tester, [TablePart(expenses)]);
    await tap(tester, find.byKey(const Key('table group')));
    expectOne(menuText('Group by'));
    expectOne(menuText('Name'));
    await tap(tester, menuText('Category'));
    expect(view().tabs.single.group, kit.id('category'));
    expectOne(shows('table group', 'Category'));
  });

  Future<void> group(WidgetTester tester, String choice) async {
    await tap(tester, find.byKey(const Key('table group')));
    await tap(tester, menuText(choice));
  }

  Future<void> release(WidgetTester tester, {int refused = 0}) async {
    kit.core.refuseNext = refused;
    kit.core.gate!.complete();
    kit.core.gate = null;
    await tester.pumpAndSettle();
  }

  Future<void> holdFilters(WidgetTester tester) async {
    await kit.show(tester, [TablePart(expenses)]);
    await kit.workspace.apply(
      mutation(
        .setTabFilter,
        page: kit.page,
        view: view().id,
        tab: view().tabs.single.id,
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

  testWidgets('a group taken back while its save waits ends as it was', (
    tester,
  ) async {
    await kit.show(tester, [TablePart(expenses)]);
    kit.core.gate = Completer();
    await group(tester, 'Category');
    expectOne(shows('table group', 'Category'));
    await group(tester, 'None');
    await release(tester);
    expect(view().tabs.single.group, isNull);
    expectOne(shows('table group', 'Group'));
  });

  testWidgets('a refused View setting takes back the one chosen after it', (
    tester,
  ) async {
    await kit.show(tester, [TablePart(expenses)]);
    kit.core.gate = Completer();
    await group(tester, 'Category');
    await tap(tester, find.byKey(const Key('table sort')));
    await tap(tester, menuText('Amount'));
    await release(tester, refused: 1);
    expect(view().tabs.single.group, isNull);
    expect(view().tabs.single.sorts, isEmpty);
    expectOne(shows('table group', 'Group'));
    expectOne(shows('table sort', 'Sort'));
  });

  testWidgets('a setting made after ungrouping a folded View is kept', (
    tester,
  ) async {
    await kit.show(tester, [TablePart(expenses)]);
    await group(tester, 'Category');
    await tap(tester, find.byKey(const Key('fold group')).first);
    kit.core.gate = Completer();
    await group(tester, 'None');
    await tap(tester, find.byKey(const Key('table sort')));
    await tap(tester, menuText('Amount'));
    await release(tester);
    expect(view().tabs.single.sorts.single.field, kit.id('amount'));
  });

  testWidgets('a filter added elsewhere survives a removal that waits', (
    tester,
  ) async {
    await holdFilters(tester);
    final tab = view().tabs.single;
    kit.change(
      mutation(
        .setTabFilter,
        page: kit.page,
        view: view().id,
        tab: tab.id,
        filters: [
          BridgeFilter(field: kit.id('amount'), matches: .notEmpty),
          ...tab.filters,
        ],
      ),
    );
    await release(tester, refused: 1);
    expect(filtered(), ['amount', 'name', 'date', 'paid'].map(kit.id));
  });
}
