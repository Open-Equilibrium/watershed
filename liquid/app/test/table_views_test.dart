import 'dart:async';

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/workspace/table_tabs.dart';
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
    kit.fake.deferReads(BridgeQueryKind.tableViews);
    await tap(tester, find.byKey(const Key('view actions')));
    await tester.tap(find.text('Delete View…'));
    await tester.pump();
    expectOne(find.textContaining('Delete the View'));
    expectNone(find.text('Delete the last View of “Expenses”?'));
    kit.fake.resumeReads();
    await tester.pumpAndSettle();
    expectOne(find.text('Delete the last View of “Expenses”?'));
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
    expectOne(kit.inTable(find.text('2 of 3 rows')));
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
      expectOne(find.text('Delete the last View of “Expenses”?'));
      expectOne(find.textContaining('The Table and its 3 rows stay in Tables'));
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
    expectNone(find.textContaining('Delete the View'));
    expectNone(find.textContaining('last View'));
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
    kit.fake.deferReads(BridgeQueryKind.tableViews);
    await tap(tester, find.byKey(const Key('view actions')));
    await tester.tap(find.text('Delete View…'));
    await tester.pump();
    await key(tester, LogicalKeyboardKey.escape);
    kit.fake.resumeReads();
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
    await tester.testTextInput.receiveAction(TextInputAction.done);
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
    await tester.tapAt(Offset.zero);
    await tester.pumpAndSettle();
  }

  testWidgets('a sort is kept on the View and orders the rows', (tester) async {
    await kit.show(tester, [TablePart(rows)]);
    await tap(tester, sortButton);
    await tap(tester, menuText('Amount'));
    expect(view().tabs.first.sorts, const [
      BridgeSort(field: 'amount', descending: false),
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

  testWidgets('a filter keeps its rows and says how many pass', (tester) async {
    await kit.show(tester, [TablePart(rows)]);
    await filterBy(tester, 'Category', 'Home');
    expect(view().tabs.first.filters.firstOrNull?.field, 'category');
    expect(view().tabs.first.filters.firstOrNull?.matches, BridgeMatch.is_);
    expect(view().tabs.first.filters.firstOrNull?.value?.text, 'home');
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
    await tester.testTextInput.receiveAction(TextInputAction.done);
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
    await tester.tapAt(Offset.zero);
    await tester.pumpAndSettle();
    expect(view().tabs.first.filters.firstOrNull?.matches, BridgeMatch.empty);
  });

  Finder tab(String name) => inside(find.byType(TabStrip), find.text(name));

  Future<String> addTab(BridgeTab tab) async {
    final added = await kit.workspace.apply(
      mutation(
        BridgeMutationKind.addTab,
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
    final added = kit.applied(BridgeMutationKind.addTab).single;
    expect(added.after, view().tabs.first.id);
    expect(
      [for (final tab in added.tabs) (tab.name, tab.layout)],
      [('Board', BridgeLayout.board)],
    );
    expect(view().tabs.map((tab) => tab.name), ['Table', 'Board']);
    expect(kit.fake.device['tab/${view().id}'], view().tabs.last.id);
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
    await tester.testTextInput.receiveAction(TextInputAction.done);
    await tester.pumpAndSettle();
    expect(view().tabs.single.name, 'Due dates');
    await tap(tester, tab('Due dates'));
    await tap(tester, menuText('Rename'));
    await tester.enterText(find.byKey(const Key('tab name')), 'Discarded');
    await key(tester, LogicalKeyboardKey.escape);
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
    final board = await addTab(tabOf(BridgeLayout.board));
    await tester.pumpAndSettle();
    await tap(tester, tab('Board'));
    await tester.tap(tab('Board'), buttons: kSecondaryButton);
    await tester.pumpAndSettle();
    await tap(tester, menuText('Delete tab'));
    expect(view().tabs.map((tab) => tab.id), isNot(contains(board)));
    expect(kit.fake.device['tab/${view().id}'], view().tabs.single.id);
  });

  testWidgets('a tab dragged onto another takes its place', (tester) async {
    await kit.show(tester, [TablePart(expenses)]);
    await addTab(tabOf(BridgeLayout.board));
    await tester.pumpAndSettle();
    final first = view().tabs.first.id;
    await tester.timedDrag(
      tab('Board'),
      tester.getCenter(tab('Table')) - tester.getCenter(tab('Board')),
      const Duration(milliseconds: 300),
    );
    await tester.pumpAndSettle();
    final moved = kit.applied(BridgeMutationKind.moveTab).single;
    expect(moved.after, isNull);
    expect(view().tabs.last.id, first);
  });

  testWidgets('Group sets the tab’s group from a value field', (tester) async {
    await kit.show(tester, [TablePart(expenses)]);
    await tap(tester, find.byKey(const Key('table group')));
    expectOne(menuText('Group by'));
    expectOne(menuText('Name'));
    await tap(tester, menuText('Category'));
    expect(view().tabs.single.group, 'category');
    expectOne(shows('table group', 'Category'));
  });

  Future<void> group(WidgetTester tester, String choice) async {
    await tap(tester, find.byKey(const Key('table group')));
    await tap(tester, menuText(choice));
  }

  Future<void> release(WidgetTester tester, {int refused = 0}) async {
    kit.fake.refuseNext = refused;
    kit.fake.gate!.complete();
    kit.fake.gate = null;
    await tester.pumpAndSettle();
  }

  Future<void> holdFilters(
    WidgetTester tester, [
    List<String> fields = const ['name', 'date', 'paid'],
    List<int> removed = const [0, 0],
  ]) async {
    await kit.show(tester, [TablePart(expenses)]);
    await kit.workspace.apply(
      mutation(
        BridgeMutationKind.setTabFilter,
        page: kit.page,
        view: view().id,
        tab: view().tabs.single.id,
        filters: [
          for (final field in fields)
            BridgeFilter(field: field, matches: BridgeMatch.notEmpty),
        ],
      ),
    );
    await tester.pumpAndSettle();
    kit.fake.gate = Completer();
    await tap(tester, find.byKey(const Key('table filter')));
    for (final at in removed) {
      await tap(tester, find.byKey(Key('remove filter $at')));
    }
  }

  Iterable<String> filtered() =>
      view().tabs.single.filters.map((filter) => filter.field);

  testWidgets('a group taken back while its save waits ends as it was', (
    tester,
  ) async {
    await kit.show(tester, [TablePart(expenses)]);
    kit.fake.gate = Completer();
    await group(tester, 'Category');
    expectOne(shows('table group', 'Category'));
    await group(tester, 'None');
    await release(tester);
    expect(view().tabs.single.group, isNull);
    expectOne(shows('table group', 'Group'));
  });

  testWidgets('a refused View setting keeps the one chosen after it', (
    tester,
  ) async {
    await kit.show(tester, [TablePart(expenses)]);
    kit.fake.gate = Completer();
    await group(tester, 'Category');
    await tap(tester, find.byKey(const Key('table sort')));
    await tap(tester, menuText('Amount'));
    await release(tester, refused: 1);
    expect(view().tabs.single.group, isNull);
    expect(view().tabs.single.sorts.single.field, 'amount');
    expectOne(shows('table group', 'Group'));
    expectOne(shows('table sort', 'Amount, ascending'));
  });

  testWidgets('two filters removed while a save waits are both gone', (
    tester,
  ) async {
    await holdFilters(tester);
    await release(tester);
    expect(filtered(), ['paid']);
  });

  testWidgets('a refused filter removal keeps the next one', (tester) async {
    await holdFilters(tester);
    await release(tester, refused: 1);
    expect(filtered(), ['name', 'paid']);
    expectOne(shows('table filter', '2 filters'));
  });

  testWidgets('a filter removal hits its own filter after an earlier one is '
      'refused', (tester) async {
    await holdFilters(tester, ['name', 'date', 'name'], [1, 0]);
    await release(tester, refused: 1);
    expect(filtered(), ['date', 'name']);
  });

  testWidgets('a filter added elsewhere survives a removal that waits', (
    tester,
  ) async {
    await holdFilters(tester, ['name', 'date', 'paid'], [0]);
    await tap(tester, find.byKey(const Key('remove filter 0')));
    final waiting = kit.fake.gate!;
    final tab = view().tabs.single;
    kit.fake.gate = null;
    await kit.fake.apply(
      mutation: mutation(
        BridgeMutationKind.setTabFilter,
        page: kit.page,
        view: view().id,
        tab: tab.id,
        filters: [
          const BridgeFilter(field: 'amount', matches: BridgeMatch.notEmpty),
          ...tab.filters,
        ],
      ),
    );
    kit.fake.gate = waiting;
    await release(tester, refused: 1);
    expect(filtered(), ['amount', 'name', 'date', 'paid']);
  });
}
