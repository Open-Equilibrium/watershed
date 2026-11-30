import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'focus_kit.dart';
import 'page_kit.dart';

void main() {
  final kit = PageKit();

  final rows = [
    expenseRow('r1', 'Groceries', '2026-11-01', 'food', 84.2, true),
    expenseRow('r2', 'Electricity', '2026-10-30', 'home', 96, false),
    expenseRow('r3', 'Rent', '2026-10-27', 'home', 950, true),
  ];

  final sortButton = find.byKey(const Key('table sort'));
  final filterButton = find.byKey(const Key('table filter'));
  final filterField = find.byKey(const Key('filter field'));
  final filterValue = find.byKey(const Key('filter value'));
  final filterMatch = find.byKey(const Key('filter match'));

  Finder menuText(String text) => find.descendant(
    of: find.byKey(const Key('table query menu')),
    matching: find.text(text),
  );

  List<String> names(WidgetTester tester) {
    final shown = {
      for (final name in ['Groceries', 'Electricity', 'Rent'])
        if (find.text(name).evaluate().isNotEmpty)
          name: tester.getTopLeft(find.text(name).first).dy,
    };
    return shown.keys.toList()..sort((a, b) => shown[a]!.compareTo(shown[b]!));
  }

  BridgeView view() => kit.fake.views[kit.page]!.firstWhere(
    (view) => view.kind == BridgeBlockKind.database,
  );

  Finder shows(String control, String text) =>
      find.descendant(of: find.byKey(Key(control)), matching: find.text(text));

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

  Future<void> sortElsewhere(WidgetTester tester) async {
    await kit.workspace.apply(
      mutation(
        BridgeMutationKind.setTabSort,
        page: kit.page,
        view: view().id,
        tab: view().tabs.first.id,
        sorts: [const BridgeSort(field: 'amount', descending: true)],
      ),
    );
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
    expect(shows('table sort', 'Amount, descending'), findsOneWidget);
    await tap(tester, find.byKey(const Key('remove sort 0')));
    expect(view().tabs.first.sorts, isEmpty);
    expect(shows('table sort', 'Sort'), findsOneWidget);
  });

  testWidgets('a second sort breaks ties of the first, in the order added', (
    tester,
  ) async {
    await kit.show(tester, [TablePart(rows)]);
    await tap(tester, sortButton);
    await tap(tester, menuText('Category'));
    await tap(tester, menuText('Amount'));
    await tap(tester, menuText('Amount'));
    expect(view().tabs.first.sorts, const [
      BridgeSort(field: 'category', descending: false),
      BridgeSort(field: 'amount', descending: true),
    ]);
    expect(names(tester), ['Groceries', 'Rent', 'Electricity']);
    expect(
      shows('table sort', 'Category, ascending, Amount, descending'),
      findsOneWidget,
    );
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
    expect(find.text('2 filters'), findsOneWidget);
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
    expect(find.text('2 of 3 rows'), findsOneWidget);
    expect(find.text('Category is Home'), findsOneWidget);
    await tap(tester, menuText('Delete the filter'));
    expect(view().tabs.first.filters, isEmpty);
    expect(find.text('3 rows'), findsOneWidget);
  });

  testWidgets('text is matched as typed, and written on ⏎', (tester) async {
    await kit.show(tester, [TablePart(rows)]);
    await openNewFilter(tester);
    expect(
      tester.widget<TextField>(filterValue).focusNode!.hasFocus,
      isTrue,
      reason: 'what is typed goes to the value as the menu opens',
    );
    await typeValue(tester, 'ren');
    expect(
      view().tabs.first.filters.firstOrNull?.matches,
      BridgeMatch.contains,
    );
    expect(names(tester), ['Rent']);
    expect(find.text('Name contains ren'), findsOneWidget);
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

  testWidgets('empty needs no value', (tester) async {
    await kit.show(tester, [
      TablePart([...rows, namedRow(4)]),
    ]);
    await openNewFilter(tester);
    await tap(tester, filterField);
    await tap(tester, menuText('Amount'));
    await tap(tester, filterMatch);
    await tap(tester, menuText('is empty'));
    expect(view().tabs.first.filters.firstOrNull?.matches, BridgeMatch.empty);
    expect(find.text('Row 4'), findsOneWidget);
    expect(find.text('1 of 4 rows'), findsOneWidget);
  });

  testWidgets('a filter removed elsewhere is not restored on close', (
    tester,
  ) async {
    await kit.show(tester, [TablePart(rows)]);
    await openNewFilter(tester);
    await typeValue(tester, 'ren');
    await kit.workspace.apply(
      mutation(
        BridgeMutationKind.setTabFilter,
        page: kit.page,
        view: view().id,
        tab: view().tabs.first.id,
      ),
    );
    await tester.pumpAndSettle();
    final writes = kit.applied(BridgeMutationKind.setTabFilter).length;
    await tester.tapAt(Offset.zero);
    await tester.pumpAndSettle();
    expect(view().tabs.first.filters, isEmpty);
    expect(kit.applied(BridgeMutationKind.setTabFilter), hasLength(writes));
  });

  testWidgets(
    'a date range whose end changes shows the rows in the new range',
    (tester) async {
      await kit.show(tester, [TablePart(rows)]);
      Future<void> range(String until) => kit.workspace.apply(
        mutation(
          BridgeMutationKind.setTabFilter,
          page: kit.page,
          view: view().id,
          tab: view().tabs.first.id,
          filters: [
            BridgeFilter(
              field: 'date',
              matches: BridgeMatch.between,
              value: cell(BridgeCellKind.date, text: '2026-10-01'),
              until: until,
            ),
          ],
        ),
      );
      await range('2026-10-29');
      await tester.pumpAndSettle();
      expect(names(tester), ['Rent']);
      await range('2026-10-31');
      await tester.pumpAndSettle();
      expect(names(tester), ['Electricity', 'Rent']);
    },
  );

  testWidgets('a sort set elsewhere shows here, and Sort reopens until esc', (
    tester,
  ) async {
    await kit.show(tester, [TablePart(rows)]);
    await sortElsewhere(tester);
    expect(names(tester), ['Rent', 'Electricity', 'Groceries']);
    expect(shows('table sort', 'Amount, descending'), findsOneWidget);
    await tap(tester, sortButton);
    expect(find.byKey(const Key('remove sort 0')), findsOneWidget);
    await key(tester, LogicalKeyboardKey.escape);
    expect(find.byKey(const Key('remove sort 0')), findsNothing);
  });

  testWidgets('a new row takes the value the filter asks for', (tester) async {
    await kit.show(tester, [TablePart(rows)]);
    await filterHome(tester);
    await tap(tester, find.text('New'));
    expect(find.text('3 of 4 rows'), findsOneWidget);
  });

  testWidgets('a new row is not given the value a not-is filter excludes', (
    tester,
  ) async {
    await kit.show(tester, [TablePart(rows)]);
    await kit.workspace.apply(
      mutation(
        BridgeMutationKind.setTabFilter,
        page: kit.page,
        view: view().id,
        tab: view().tabs.first.id,
        filters: [
          BridgeFilter(
            field: 'category',
            matches: BridgeMatch.isNot,
            value: cell(BridgeCellKind.select, text: 'home'),
          ),
        ],
      ),
    );
    await tester.pumpAndSettle();
    await tap(tester, find.text('New'));
    expect(find.text('2 of 4 rows'), findsOneWidget);
    expect(kit.applied(BridgeMutationKind.setCell), isEmpty);
  });

  testWidgets('an emptied value removes the filter and refuses nothing', (
    tester,
  ) async {
    await kit.show(tester, [TablePart(rows)]);
    await openNewFilter(tester);
    await tester.testTextInput.receiveAction(TextInputAction.done);
    await tester.pumpAndSettle();
    expect(find.textContaining('This is not'), findsNothing);
    await typeValue(tester, 'ren');
    expect(view().tabs.first.filters, isNotEmpty);
    await typeValue(tester, '');
    expect(view().tabs.first.filters, isEmpty);
  });

  testWidgets('deleting a field counts every row, not those shown', (
    tester,
  ) async {
    await kit.show(tester, [TablePart(rows)]);
    await filterHome(tester);
    await tester.tap(
      kit.inTable(find.text('Amount')),
      buttons: kSecondaryButton,
    );
    await tester.pumpAndSettle();
    await tap(tester, find.text('Delete field…'));
    expect(find.textContaining('all 3 rows'), findsOneWidget);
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

  testWidgets('a table with no field to filter disables Filter', (
    tester,
  ) async {
    await kit.show(tester, [
      TablePart(
        rows,
        fields: const [
          BridgeField(
            id: 'total',
            name: 'Total',
            kind: BridgeFieldKind.button,
            options: [],
            formula: '',
          ),
        ],
      ),
    ]);
    expect(find.byTooltip('No field can be filtered'), findsOneWidget);
    await tap(tester, filterButton);
    expect(find.byKey(const Key('table query menu')), findsNothing);
  });

  testWidgets('a formula field is offered by Sort and Group by', (
    tester,
  ) async {
    await kit.show(tester, [
      TablePart(
        rows,
        fields: [
          ...expenseFields,
          const BridgeField(
            id: 'share',
            name: 'Share',
            kind: BridgeFieldKind.formula,
            options: [],
            formula: '',
          ),
        ],
      ),
    ]);
    await tap(tester, sortButton);
    await tap(tester, menuText('Share'));
    expect(view().tabs.first.sorts, const [
      BridgeSort(field: 'share', descending: false),
    ]);
    await tap(tester, find.byKey(const Key('table group')));
    expect(menuText('Share'), findsOneWidget);
  });
}
