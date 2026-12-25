import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/app_locale.dart';
import 'package:liquid/src/menu.dart';
import 'package:liquid/src/rust/api/calculation.dart';
import 'package:liquid/src/rust/api/chart.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/workspace/calculation_block.dart';
import 'package:liquid/src/workspace/cell_values.dart';
import 'package:liquid/src/workspace/section/section_model.dart' show edit;
import 'package:liquid/src/workspace/section_block.dart';
import 'package:liquid/src/workspace/table_groups.dart' show isoDay;
import 'package:liquid/src/workspace/workspace_state.dart' show OpenPage, query;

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

  testWidgets('everything that counts the rows of today moves on at midnight, '
      'and nothing is read again where nothing counts them', (tester) async {
    await kit.show(tester, [
      const TextPart('Due '),
      TablePart([
        expenseRow('r1', 'Tomorrow', dayAt(1), 'food', 70, false),
        expenseRow('r2', 'Day after', dayAt(2), 'food', 80, false),
        expenseRow('r3', 'Too', dayAt(2), 'food', 90, false),
      ]),
      const ChartPart(BridgeChartSetup(kind: .bar, value: .count)),
      const CalculationPart([
        BridgeLineSetup(label: 'Due', formula: '', style: .plain),
      ]),
      const ChartPart(BridgeChartSetup(kind: .bar, value: .count)),
    ]);
    final [section, table, chart, calculation, drawn] = [
      for (final view in kit.views) view.block,
    ];
    final sum = 'SUM({${kit.page}.$chart})';
    void draw(String block, BridgeChartSetup setup) => kit.change(
      mutation(.setChart, page: kit.page, block: block, chart: setup),
    );
    void count(BridgeFilter filter) => draw(
      chart,
      BridgeChartSetup(
        kind: .bar,
        table: table,
        value: .count,
        filters: [filter],
      ),
    );
    count(onDate(.is_, day: 1));
    final counted = kit
        .change(
          mutation(
            .addField,
            block: table,
            last: true,
            text: 'Counted',
            fieldKind: .formula,
          ),
        )
        .field;
    kit
      ..change(
        mutation(.setFieldFormula, block: table, field: counted, text: sum),
      )
      ..change(
        mutation(
          .setLine,
          page: kit.page,
          block: calculation,
          line: kit.id('line 0'),
          lineSetup: BridgeLineSetup(label: 'Due', formula: sum, style: .plain),
        ),
      )
      ..change(
        mutation(
          .editSection,
          page: kit.page,
          block: section,
          edits: [edit(.value, at: 5, text: sum)],
        ),
      );
    draw(
      drawn,
      BridgeChartSetup(
        kind: .bar,
        page: kit.page,
        block: calculation,
        value: .count,
      ),
    );
    await tester.pumpAndSettle();
    void expectCounted(int rows) {
      final charts = find.byWidgetPredicate(
        (widget) =>
            widget is Semantics &&
            (widget.properties.label?.endsWith(' $rows') ?? false),
      );
      expect(charts, findsNWidgets(2));
      expect(kit.inTable(find.text('$rows')), findsNWidgets(3));
      expectOne(inside(find.byType(CalculationBlock), find.text('$rows')));
      expect(kit.texts.last, 'Due $rows');
      expectOne(inside(find.byType(SectionBlock), find.text('$rows')));
    }

    expectCounted(1);
    kit.core.asked.clear();
    await nextDay(tester);
    expect(kit.core.asked, isEmpty);
    expectCounted(1);

    count(onDate(.moving, moving: .today));
    await tester.pumpAndSettle();
    expectCounted(1);
    await nextDay(tester);
    expectCounted(2);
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

  testWidgets('the week of a filter, of groups and of the Calendar begins on '
      'the day the region says', (tester) async {
    final today = DateTime.now().weekday;
    for (final (begins, back) in [
      (0, today - DateTime.monday),
      (6, today % DateTime.daysPerWeek),
    ]) {
      final kit = CoreKit(weekBegins: begins);
      final days = [
        for (final day in [-1, 0, 6, 7]) dayAt(day - back),
      ];
      await kit.show(tester, [
        TablePart([
          for (final (at, day) in days.indexed)
            expenseRow('r$at', 'Row $at', day, 'food', 1, false),
        ]),
      ]);
      final table = kit.views.first.block;
      final groups = kit.core
          .now(
            (bridge) => bridge.query(
              query: query(
                .groups,
                block: table,
                field: kit.id('date'),
                groupUnit: .week,
              ),
            ),
          )
          .groups;
      expect(
        {for (final group in groups) group.value.text: group.count},
        {dayAt(-back - 7): 1, dayAt(-back): 2, dayAt(-back + 7): 1},
      );
      final date = kit.id('date');
      final week = BridgeFilter(
        field: date,
        matches: .moving,
        moving: .thisWeek,
      );
      final second = textValue(.date, dayAt(1 - back));
      await setTab(
        tester,
        .setTabFilter,
        of: kit,
        filters: [
          week,
          BridgeFilter(field: date, matches: .below, value: second),
        ],
      );
      await tap(tester, find.text('New'));
      expect(
        [
          for (final cell in kit.core.rowsOf(table).last.cells)
            if (cell.field == date) cell.value.text,
        ],
        [dayAt(-back)],
      );
      await setTab(tester, .setTabFilter, of: kit, filters: [week]);
      await setTab(tester, .setTabLayout, of: kit, layout: .calendar);
      await setTab(tester, .setTabWeek, of: kit, on: true);
      await tap(tester, find.byKey(const Key('this month')));
      for (final (at, day) in days.indexed) {
        final within = at == 1 || at == 2 ? findsOneWidget : findsNothing;
        expect(find.byKey(Key('day $day')), within);
        expect(find.text('Row $at'), within);
      }
      await tester.pumpWidget(const SizedBox());
    }
  });

  test('a region says on which day its week begins', () {
    expect(
      [
        for (final locale in const [
          Locale('de', 'AT'),
          Locale('en', 'GB'),
          Locale('en', 'US'),
          Locale('xx'),
        ])
          weekBeginsAfterMonday([locale]),
      ],
      [0, 0, 6, 6],
    );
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
