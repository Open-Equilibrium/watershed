import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/rust/api/workspace.dart';

import 'focus_kit.dart';
import 'page_kit.dart';

void main() {
  final kit = PageKit();

  final rows = expenseRows;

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
    expect(find.text('3 of 4 rows'), findsOneWidget);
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
}
