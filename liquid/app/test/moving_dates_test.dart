import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/menu.dart';
import 'package:liquid/src/rust/api/chart.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/workspace/table_groups.dart' show isoDay;

import 'automations_test.dart' show addAutomation, openAutomations, saved;
import 'core_kit.dart';
import 'focus_kit.dart';

void main() {
  final kit = CoreKit();

  String dayAt(int offset) {
    final now = DateTime.now();
    return isoDay(DateTime(now.year, now.month, now.day + offset));
  }

  List<BridgeRow> around() => [
    expenseRow('r1', 'Yesterday', dayAt(-1), 'food', 1, false),
    expenseRow('r2', 'Today', dayAt(0), 'food', 3, false),
    expenseRow('r3', 'Last day', dayAt(6), 'food', 2, false),
    expenseRow('r4', 'Day after', dayAt(7), 'food', 4, false),
  ];

  List<String> shown() => [
    for (final name in ['Yesterday', 'Today', 'Last day', 'Day after'])
      if (kit.inTable(find.text(name)).evaluate().isNotEmpty) name,
  ];

  Finder inMenu(String text) =>
      inside(find.byKey(const Key('table query menu')), find.text(text));

  List<BridgeFilter> filters() => kit.views.first.tabs.first.filters;

  Future<void> filterDate(WidgetTester tester) async {
    await tap(tester, find.byKey(const Key('table filter')));
    await tap(tester, inMenu('Add a filter'));
    await tap(tester, find.byKey(const Key('filter field')));
    await tap(tester, inMenu('Date'));
  }

  Future<void> nextDay(WidgetTester tester) async {
    kit.core.pass(const Duration(days: 1));
    final now = DateTime.now();
    final midnight = DateTime(now.year, now.month, now.day + 1);
    await tester.pump(midnight.difference(now) + const Duration(seconds: 2));
    await tester.pumpAndSettle();
  }

  Future<void> type(WidgetTester tester, String field, String text) async {
    await tester.enterText(find.byKey(Key(field)), text);
    await tester.testTextInput.receiveAction(.done);
    await tester.pumpAndSettle();
  }

  testWidgets('a filter on the next 7 days is one click and moves on at '
      'midnight', (tester) async {
    await kit.show(tester, [TablePart(around())]);
    await filterDate(tester);
    for (final words in [
      'Today',
      'Tomorrow',
      'This week',
      'This month',
      'Past 7 days',
    ]) {
      expectOne(inMenu(words));
    }
    await tap(tester, inMenu('Next 7 days'));
    expect(
      (filters().single.matches, filters().single.moving),
      (BridgeMatch.moving, BridgeMovingDate.nextSevenDays),
    );
    expect(shown(), ['Today', 'Last day']);
    await tester.tapAt(.zero);
    await tester.pumpAndSettle();
    expectOne(find.text('Date: next 7 days'));
    expectOne(find.text('2 of 4 rows'));

    await nextDay(tester);
    expect(shown(), ['Last day', 'Day after']);
    await nextDay(tester);
    expect(shown(), ['Last day', 'Day after']);
    for (var day = 0; day < 5; day++) {
      await nextDay(tester);
    }
    expect(shown(), ['Day after']);
  });

  testWidgets('a new row in a Table filtered by a moving date gets a day that '
      'shows it', (tester) async {
    await kit.show(tester, [TablePart(around())]);
    await filterDate(tester);
    await tap(tester, inMenu('Tomorrow'));
    await tester.tapAt(.zero);
    await tester.pumpAndSettle();
    expect(shown(), isEmpty);
    await tap(tester, find.text('New'));
    expectOne(find.text('1 of 5 rows'));
    final added = kit.core.ask(.rows, block: kit.views.first.block).rows.last;
    final date = added.cells.singleWhere(
      (cell) => cell.field == kit.id('date'),
    );
    expect(date.value.text, dayAt(1));
  });

  testWidgets('before, after and between take days and keep what was typed', (
    tester,
  ) async {
    await kit.show(tester, [TablePart(around())]);
    await filterDate(tester);
    await tap(tester, inMenu('Before…'));
    await type(tester, 'filter value', 'soon');
    expect(filters(), isEmpty);
    expectOne(find.textContaining('This is not'));
    await type(tester, 'filter value', dayAt(0));
    expect(shown(), ['Yesterday']);

    await tap(tester, find.byKey(const Key('filter match')));
    await tap(tester, inMenu('is after'));
    await type(tester, 'filter value', dayAt(6));
    expect(shown(), ['Day after']);

    await tap(tester, find.byKey(const Key('filter match')));
    await tap(tester, inMenu('is between'));
    await type(tester, 'filter value', dayAt(0));
    expect(filters().single.matches, BridgeMatch.above);
    await type(tester, 'filter until', dayAt(6));
    expect(
      (
        filters().single.matches,
        filters().single.value?.text,
        filters().single.until,
      ),
      (BridgeMatch.between, dayAt(0), dayAt(6)),
    );
    expect(shown(), ['Today', 'Last day']);
  });

  testWidgets('a Chart with a moving date is read again on a new day', (
    tester,
  ) async {
    await kit.show(tester, [
      TablePart(around()),
      const ChartPart(BridgeChartSetup(kind: .bar, value: .count)),
    ]);
    final [table, chart] = [for (final view in kit.views) view.block];
    void setup(List<BridgeFilter> filters) => kit.change(
      mutation(
        .setChart,
        page: kit.page,
        block: chart,
        chart: BridgeChartSetup(
          kind: .bar,
          table: table,
          value: .count,
          group: kit.id('category'),
          filters: filters,
        ),
      ),
    );
    int reads() => kit.core.asked.where((ask) => ask.kind == .chart).length;
    setup([
      BridgeFilter(
        field: kit.id('date'),
        matches: .moving,
        moving: .nextSevenDays,
      ),
    ]);
    await tester.pumpAndSettle();
    var before = reads();
    await nextDay(tester);
    expect(reads(), before + 1);

    setup(const []);
    await tester.pumpAndSettle();
    before = reads();
    await nextDay(tester);
    expect(reads(), before);
  });

  testWidgets('a condition of an Automation takes a moving date and two days', (
    tester,
  ) async {
    final kit = CoreKit(statusBar: true);
    await kit.show(tester, [TablePart(expenses)]);
    addAutomation(
      kit,
      'Soon due',
      conditions: [BridgeFilter(field: kit.id('date'), matches: .notEmpty)],
    );
    await tester.pumpAndSettle();
    await openAutomations(tester);
    await tap(tester, find.text('Soon due'));
    Future<void> pick(String token, String choice) async {
      await tap(tester, find.byKey(Key('token $token')));
      await tap(tester, inside(find.byType(Menu), find.text(choice)));
    }

    await pick('test 0', 'is in');
    BridgeFilter condition() => saved(kit).conditions.single;
    expect(condition().moving, BridgeMovingDate.nextSevenDays);
    await pick('value 0', 'this week');
    expect(condition().moving, BridgeMovingDate.thisWeek);

    await pick('test 0', 'is before');
    expect(condition().moving, isNull);
    await pick('test 0', 'is between');
    expect((condition().value?.text, condition().until), (dayAt(0), dayAt(0)));
    await type(tester, 'until 0', dayAt(3));
    expect((condition().value?.text, condition().until), (dayAt(0), dayAt(3)));
    await type(tester, 'value 0', dayAt(1));
    expect((condition().value?.text, condition().until), (dayAt(1), dayAt(3)));
  });
}
