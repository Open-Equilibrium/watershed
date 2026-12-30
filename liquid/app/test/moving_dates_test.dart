import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/app_locale.dart';
import 'package:liquid/src/rust/api/chart.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/workspace/cell_values.dart';
import 'package:liquid/src/workspace/section/section_model.dart' show edit;
import 'package:liquid/src/workspace/section_block.dart';
import 'package:liquid/src/workspace/table_groups.dart' show isoDay;
import 'package:liquid/src/workspace/workspace_state.dart' show OpenPage;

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
    await tester.pump(midnight.difference(now) + const Duration(minutes: 1));
    await tester.pumpAndSettle();
  }

  BridgeFilter onDate(
    BridgeMatch matches, {
    int? day,
    BridgeMovingDate? moving,
  }) => BridgeFilter(
    field: kit.id('date'),
    matches: matches,
    value: day == null ? null : textValue(.date, dayAt(day)),
    moving: moving,
  );

  Future<void> setTab(
    WidgetTester tester,
    BridgeMutationKind kind, {
    CoreKit? of,
    List<BridgeFilter> filters = const [],
    BridgeLayout layout = .table,
    bool on = false,
  }) async {
    final shown = of ?? kit;
    final view = shown.views.first;
    shown.change(
      mutation(
        kind,
        page: shown.page,
        view: view.id,
        tab: view.tabs.first.id,
        filters: filters,
        layout: layout,
        on: on,
      ),
    );
    await tester.pumpAndSettle();
  }

  Map<String, String?> newest() => {
    for (final cell in kit.core.rowsOf(kit.views.first.block).last.cells)
      kit.nameOf(cell.field)!: kit.nameOf(cell.value.text),
  };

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

  testWidgets('between waits for its second day', (tester) async {
    await kit.show(tester, [TablePart(around())]);
    await filterDate(tester);
    await tap(tester, inMenu('Before…'));
    await tap(tester, find.byKey(const Key('filter match')));
    await tap(tester, inMenu('is between'));
    await tester.enterText(find.byKey(const Key('filter value')), dayAt(0));
    await tester.testTextInput.receiveAction(.done);
    await tester.pumpAndSettle();
    expect(filters(), isEmpty);
  });

  testWidgets('a new row gets the one day that every filter of the field '
      'takes, and none where there is none', (tester) async {
    await kit.show(tester, [TablePart(around())]);
    final next = onDate(.moving, moving: .nextSevenDays);
    for (final (filters, day) in [
      ([onDate(.moving, moving: .tomorrow), next], 1),
      ([next, onDate(.moving, moving: .tomorrow)], 1),
      ([next, onDate(.is_, day: 3)], 3),
      ([next, onDate(.above, day: 3)], 4),
      ([onDate(.above, day: 3), onDate(.below, day: 0)], null),
    ]) {
      await setTab(tester, .setTabFilter, filters: filters);
      await tap(tester, find.text('New'));
      expect(newest()['date'], day == null ? null : dayAt(day));
    }
  });

  testWidgets('a new card gets the day its filters take, and the column or '
      'the day the person chose stands', (tester) async {
    await kit.show(tester, [
      TablePart([
        ...around(),
        expenseRow('r5', 'Rent', dayAt(1), 'home', 1, false),
      ]),
    ]);
    await setTab(
      tester,
      .setTabFilter,
      filters: [
        onDate(.moving, moving: .nextSevenDays),
        onDate(.above, day: 0),
      ],
    );
    await setTab(tester, .setTabLayout, layout: .board);
    final home = find.ancestor(
      of: inside(find.byKey(const Key('column header')), find.text('Home')),
      matching: find.byKey(const Key('board column')),
    );
    await tap(tester, inside(home, find.text('New')));
    expect(newest(), {'category': 'home', 'date': dayAt(1)});
    await key(tester, .escape);

    await setTab(tester, .setTabLayout, layout: .calendar);
    final mouse = await tester.createGesture(kind: .mouse);
    addTearDown(mouse.removePointer);
    await mouse.addPointer(
      location: tester.getCenter(find.byKey(Key('day ${dayAt(0)}'))),
    );
    await tester.pumpAndSettle();
    await tap(tester, find.byKey(Key('add on ${dayAt(0)}')));
    expect(newest(), {'date': dayAt(0)});
  });

  testWidgets('a Chart with a moving date is read again on a new day', (
    tester,
  ) async {
    await kit.show(tester, [
      TablePart(around()),
      const ChartPart(BridgeChartSetup(kind: .bar, value: .count)),
    ]);
    final [table, chart] = [for (final view in kit.views) view.block];
    kit.change(
      mutation(
        .setChart,
        page: kit.page,
        block: chart,
        chart: BridgeChartSetup(
          kind: .bar,
          table: table,
          value: .count,
          group: kit.id('category'),
          filters: [onDate(.moving, moving: .nextSevenDays)],
        ),
      ),
    );
    await tester.pumpAndSettle();
    int reads() => kit.core.asked.where((ask) => ask.kind == .chart).length;
    final before = reads();
    await nextDay(tester);
    expect(reads(), before + 1);
  });

  testWidgets('the Calendar begins its week on the day the region says', (
    tester,
  ) async {
    expect(weekBeginsAfterMonday(const [Locale('en', 'GB')]), 0);
    final kit = CoreKit(weekBegins: 6);
    final sunday = -(DateTime.now().weekday % 7);
    await kit.show(tester, [TablePart(around())]);
    await setTab(tester, .setTabLayout, of: kit, layout: .calendar);
    await setTab(tester, .setTabWeek, of: kit, on: true);
    await tap(tester, find.byKey(const Key('this month')));
    expectOne(find.byKey(Key('day ${dayAt(sunday)}')));
    expectOne(find.byKey(Key('day ${dayAt(sunday + 6)}')));
  });

  testWidgets('a new first day of a condition keeps its second', (
    tester,
  ) async {
    final kit = CoreKit(statusBar: true);
    await kit.show(tester, [TablePart(expenses)]);
    addAutomation(
      kit,
      'Soon due',
      conditions: [
        BridgeFilter(
          field: kit.id('date'),
          matches: .between,
          value: textValue(.date, dayAt(0)),
          until: dayAt(3),
        ),
      ],
    );
    await tester.pumpAndSettle();
    await openAutomations(tester);
    await tap(tester, find.text('Soon due'));
    await tester.enterText(find.byKey(const Key('value 0')), dayAt(1));
    await tester.testTextInput.receiveAction(.done);
    await tester.pumpAndSettle();
    final condition = saved(kit).conditions.single;
    expect((condition.value?.text, condition.until), (dayAt(1), dayAt(3)));
  });

  testWidgets('a value in a Section moves on at midnight on a Page that shows '
      'nothing else of that day', (tester) async {
    await kit.show(tester, [
      TablePart([
        expenseRow('r1', 'Today', dayAt(0), 'food', 70, false),
        expenseRow('r2', 'Tomorrow', dayAt(1), 'food', 80, false),
        expenseRow('r3', 'Too', dayAt(1), 'food', 90, false),
      ]),
      const ChartPart(BridgeChartSetup(kind: .bar, value: .count)),
    ]);
    final [table, chart] = [for (final view in kit.views) view.block];
    kit.change(
      mutation(
        .setChart,
        page: kit.page,
        block: chart,
        chart: BridgeChartSetup(
          kind: .bar,
          table: table,
          value: .count,
          filters: [onDate(.moving, moving: .today)],
        ),
      ),
    );
    final area = kit.workspace.open.value!.area;
    final page = kit
        .change(mutation(.createPage, area: area, text: 'Summary'))
        .page!;
    final section = kit
        .change(mutation(.addSection, page: page, text: 'Due '))
        .block;
    kit.change(
      mutation(
        .editSection,
        page: page,
        block: section,
        edits: [edit(.value, at: 5, text: 'SUM({${kit.page}.$chart})')],
      ),
    );
    kit.workspace.open.value = OpenPage(area, page);
    await tester.pumpAndSettle();
    Finder value(int rows) =>
        inside(find.byType(SectionBlock), find.text('$rows'));
    expectOne(value(1));
    await nextDay(tester);
    expectOne(value(2));
  });
}
