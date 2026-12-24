import 'dart:async';
import 'dart:convert';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/calculation.dart';
import 'package:liquid/src/rust/api/chart.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/workspace/chart_block.dart';
import 'package:liquid/src/workspace/chart_panel.dart';
import 'package:liquid/src/workspace/table_groups.dart';
import 'package:liquid/src/workspace/time_chart.dart';

import 'focus_kit.dart';
import 'core_kit.dart';

void main() {
  final kit = CoreKit();
  final panel = find.byKey(const Key('chart panel'));
  Finder inPanel(Finder finder) => inside(panel, finder);
  Finder inChart(Finder finder) => inside(find.byType(ChartBlock), finder);
  const barCount = BridgeChartSetup(kind: .bar, value: .count);

  BridgeChartSetup lastSet() => kit.applied(.setChart).last.chart!;

  testWidgets('/chart adds a Chart; its panel picks the data', (tester) async {
    await kit.show(tester, [TablePart(expenses), const TextPart('')]);
    await tester.tap(section(0));
    await tester.pump();
    await typeIn(tester, '/');
    await typeIn(tester, 'chart');
    await key(tester, .enter);
    expect(kit.views.map((view) => view.kind), contains(BridgeBlockKind.chart));
    expectOne(inChart(find.text('Choose data')));

    await tap(tester, find.byKey(const Key('chart data')));
    expectOne(inPanel(find.text('Used by')));
    await tap(tester, find.byKey(const Key('chart Rows from')));
    await tap(tester, find.text('Expenses · Table'));
    final table = kit.views.first.block;
    expect(lastSet().table, table);
    expect(inPanel(find.text('Table')), findsWidgets, reason: 'Uses');

    await tap(tester, find.byKey(const Key('chart Group by')));
    await tap(tester, find.text('Category').last);
    expect(kit.nameOf(lastSet().group), 'category');
    await tap(tester, find.byKey(const Key('chart Value')));
    await tap(tester, find.text('Sum of Amount'));
    expect(
      (
        lastSet().value,
        kit.nameOf(lastSet().field),
        kit.nameOf(lastSet().group),
      ),
      (BridgeChartValue.sum, 'amount', 'category'),
    );
  });

  testWidgets('a Chart setting chosen before the chart reloads keeps the '
      'earlier one', (tester) async {
    await kit.show(tester, [TablePart(expenses), const ChartPart(barCount)]);
    final views = kit.views;
    await kit.workspace.apply(
      mutation(
        .setChart,
        page: kit.page,
        block: views.last.block,
        chart: BridgeChartSetup(
          kind: .bar,
          table: views.first.block,
          value: .count,
        ),
      ),
    );
    await tester.pumpAndSettle();
    await tap(tester, find.byKey(const Key('chart data')));
    kit.core.deferReads(.chart);
    await tap(tester, find.byKey(const Key('chart Group by')));
    await tap(tester, find.text('Category').last);
    await tap(tester, find.byKey(const Key('chart kind')));
    await tap(tester, find.text('Pie'));
    kit.core.resumeReads();
    await tester.pumpAndSettle();
    expect(
      (lastSet().kind, kit.nameOf(lastSet().group)),
      (BridgeChartKind.pie, 'category'),
    );
  });

  Future<void> chooseKind(WidgetTester tester, String kind) async {
    await tap(tester, find.byKey(const Key('chart kind')));
    await tap(tester, find.text(kind).last);
  }

  testWidgets('a kind chosen back before the earlier choice is saved wins', (
    tester,
  ) async {
    await kit.show(tester, [const ChartPart(barCount)]);
    kit.core.deferReads(.chart);
    await chooseKind(tester, 'Pie');
    await chooseKind(tester, 'Bar');
    kit.core.resumeReads();
    await tester.pumpAndSettle();
    expect(lastSet().kind, BridgeChartKind.bar);
    expectOne(inChart(find.text('Bar')));
  });

  testWidgets('choosing what a Chart already shows writes nothing', (
    tester,
  ) async {
    await kit.show(tester, [TablePart(expenses), const ChartPart(barCount)]);
    await tap(tester, find.byKey(const Key('chart data')));
    for (final (field, choice) in [
      ('Rows from', 'Expenses · Table'),
      ('Group by', 'Category'),
    ]) {
      await tap(tester, find.byKey(Key('chart $field')));
      await tap(tester, find.text(choice).last);
    }
    final written = kit.applied(.setChart).length;
    for (final (field, choice) in [
      ('Rows from', 'Expenses · Table'),
      ('Group by', 'Category'),
      ('Value', 'Count of rows'),
      ('Kind', 'Bar'),
    ]) {
      await tap(tester, find.byKey(Key('chart $field')));
      await tap(tester, find.text(choice).last);
    }
    expect(kit.applied(.setChart), hasLength(written));
    expect(kit.nameOf(lastSet().group), 'category');
  });

  Future<void> lineChartOf(WidgetTester tester, String title) async {
    await kit.show(tester, [
      CalculationPart(const [
        BridgeLineSetup(label: 'Rent', formula: '900', style: .plain),
      ], title: title),
      const ChartPart(barCount),
    ]);
    final views = kit.views;
    await kit.workspace.apply(
      mutation(
        .setChart,
        page: kit.page,
        block: views.last.block,
        chart: BridgeChartSetup(
          kind: .line,
          page: kit.page,
          block: views.first.block,
          value: .count,
        ),
      ),
    );
    await tester.pumpAndSettle();
  }

  testWidgets('a Chart whose data was deleted says so in its place and offers '
      'other data until it returns', (tester) async {
    await kit.show(tester, [
      TablePart(expenses),
      CalculationPart(const [
        BridgeLineSetup(label: 'Rent', formula: '900', style: .plain),
      ], title: 'Budget'),
      const ChartPart(barCount),
    ]);
    final [expensesView, budget, chart] = kit.views;
    final source = kit.core.addSource('bank.csv', utf8.encode('Amount\n1\n'));
    final other = kit.change(
      mutation(.createPage, area: kit.core.areas.single.id, text: 'Sums'),
    );
    final away = kit.change(mutation(.addCalculationBlock, page: other.page));
    kit.change(
      mutation(.createTable, area: kit.core.areas.single.id, text: 'Trips'),
    );
    final choose = inChart(find.text('Choose data'));
    final never = find.text(
      'Choose its data from a Table, a calculation or a Source',
    );
    expectOne(never);
    expectOne(choose);

    BridgeChartSetup of({
      String? table,
      String? page,
      String? block,
      String? source,
    }) => BridgeChartSetup(
      kind: .bar,
      table: table,
      page: page,
      block: block,
      source: source,
      value: .count,
    );
    final cases = [
      (
        of(table: expensesView.block),
        () => kit.change(mutation(.deleteTable, block: expensesView.block)),
        'The Table this Chart shows was deleted.',
        'Deleted Table',
      ),
      (
        of(source: source),
        () => kit.core.now((bridge) => bridge.removeSource(sourceId: source)),
        'The Source this Chart shows was deleted.',
        'Deleted Source',
      ),
      (
        of(page: kit.page, block: budget.block),
        () =>
            kit.change(mutation(.removeView, page: kit.page, view: budget.id)),
        'The Calculation this Chart shows was deleted.',
        'Deleted Calculation',
      ),
      (
        of(page: other.page, block: away.block),
        () => kit.change(mutation(.deletePage, page: other.page)),
        'The Page of this Calculation was deleted.',
        'Deleted Calculation',
      ),
    ];
    for (final (setup, delete, says, chosen) in cases) {
      kit.change(
        mutation(.setChart, page: kit.page, block: chart.block, chart: setup),
      );
      await tester.pumpAndSettle();
      expectNone(choose);
      final said = find.text('$says Restore it, or choose other data.');
      delete();
      await tester.pumpAndSettle();
      expectOne(inChart(said));
      expectOne(choose);
      expectNone(never);

      await tap(tester, choose);
      expectOne(panel);
      final rowsFrom = inPanel(find.text(chosen)).first;
      final named = tester.widgetList(find.textContaining('Deleted')).length;
      await tap(tester, rowsFrom);
      expectOne(find.textContaining('Trips · Table').hitTestable());
      expect(find.textContaining('Deleted'), findsNWidgets(named));
      await tap(tester, rowsFrom);
      await tap(tester, choose);
      expectNone(panel);

      await kit.workspace.undo();
      await tester.pumpAndSettle();
      expectNone(said);
      expectNone(choose);
    }
  });

  testWidgets('a line chart of one point asks for a second', (tester) async {
    await lineChartOf(tester, 'Budget');
    expectOne(inChart(find.text('from Budget')));
    expectOne(inChart(find.text('A line needs two points')));
  });

  testWidgets('a Chart lists the Table and Calculation Block whose formulas '
      'read it under Used by', (tester) async {
    await kit.show(tester, [
      TablePart(expenses),
      CalculationPart(const [
        BridgeLineSetup(label: 'Rent', formula: '900', style: .plain),
      ], title: 'Budget'),
      const ChartPart(barCount),
    ]);
    final views = kit.views;
    final chart = '{${kit.page}.${views.last.block}}';
    await tap(tester, find.byKey(const Key('chart data')));
    expectOne(inPanel(find.textContaining('appears here')));
    final share = kit
        .change(
          mutation(
            .addField,
            block: views.first.block,
            last: true,
            text: 'Share',
            fieldKind: .formula,
          ),
        )
        .field;
    kit.change(
      mutation(
        .setFieldFormula,
        block: views.first.block,
        field: share,
        text: chart,
      ),
    );
    kit.change(
      mutation(
        .setLine,
        page: kit.page,
        block: views[1].block,
        line: kit.id('line 0'),
        lineSetup: BridgeLineSetup(
          label: 'Rent',
          formula: 'SUM($chart)',
          style: .plain,
        ),
      ),
    );
    await tester.pumpAndSettle();
    expectOne(inPanel(find.text('Expenses')));
    expectOne(inPanel(find.text('Budget')));
    kit.change(
      mutation(
        .setFieldFormula,
        block: views.first.block,
        field: share,
        text: '1',
      ),
    );
    await tester.pumpAndSettle();
    expectNone(inPanel(find.text('Expenses')));
    expectOne(inPanel(find.text('Budget')));
  });

  testWidgets('a Chart that was never read keeps its saved setup', (
    tester,
  ) async {
    const saved = BridgeChartSetup(
      kind: .line,
      group: 'category',
      value: .sum,
      field: 'amount',
    );
    await kit.show(tester, before: () => kit.core.refuseNextQuery = .chart, [
      TablePart(expenses),
      const ChartPart(saved),
    ]);
    kit.core.refuseNextQuery = .chart;
    for (final shown in ['Bar', 'Line']) {
      await chooseKind(tester, 'Pie');
      expect(kit.applied(.setChart), isEmpty);
      expectOne(inside(find.byKey(const Key('chart kind')), find.text(shown)));
    }
    await chooseKind(tester, 'Pie');
    expect(
      (
        lastSet().kind,
        kit.nameOf(lastSet().group),
        kit.nameOf(lastSet().field),
      ),
      (BridgeChartKind.pie, 'category', 'amount'),
    );
  });

  testWidgets('a choice is refused when the Chart cannot be read again', (
    tester,
  ) async {
    await kit.show(tester, [TablePart(expenses), const ChartPart(barCount)]);
    await tap(tester, find.byKey(const Key('chart data')));
    await tap(tester, find.byKey(const Key('chart Rows from')));
    await tap(tester, find.text('Expenses · Table').last);
    final gate = kit.core.gate = Completer();
    await tap(tester, find.byKey(const Key('chart Group by')));
    await tap(tester, find.text('Category').last);
    kit.core.refuseQueries = 'refused';
    await chooseKind(tester, 'Pie');
    kit.core.gate = null;
    gate.complete();
    await tester.pumpAndSettle();
    kit.core.refuseQueries = null;
    expect(
      (lastSet().kind, kit.nameOf(lastSet().group)),
      (BridgeChartKind.bar, 'category'),
    );
  });

  Future<void> ofExpenses(
    WidgetTester tester, [
    BridgeChartSetup setup = barCount,
  ]) async {
    await kit.show(tester, [TablePart(expenses), ChartPart(setup)]);
    await tap(tester, find.byKey(const Key('chart data')));
    await tap(tester, find.byKey(const Key('chart Rows from')));
    await tap(tester, find.text('Expenses · Table').last);
  }

  Future<void> choose(WidgetTester tester, String field, String choice) async {
    await tap(tester, find.byKey(Key('chart $field')));
    await tap(tester, find.text(choice).last);
  }

  BridgeChart drawn() =>
      kit.core.ask(.chart, page: kit.page, block: kit.views.last.block).chart!;

  testWidgets('a Chart takes the filters a View has', (tester) async {
    await ofExpenses(tester);
    expect(drawn().points.single.value, expenses.length);
    await tap(tester, find.byKey(const Key('chart Filter')));
    final menu = find.byKey(const Key('table query menu'));
    await tap(tester, find.text('Add a filter'));
    await tap(tester, find.byKey(const Key('filter field')));
    await tap(tester, inside(menu, find.text('Category')));
    await tap(tester, find.byKey(const Key('filter match')));
    await tap(tester, inside(menu, find.text('is not')));
    await tap(tester, inside(menu, find.text('Food')));
    final filter = lastSet().filters.single;
    expect(
      (
        kit.nameOf(filter.field),
        filter.matches,
        kit.nameOf(filter.value!.text),
      ),
      ('category', BridgeMatch.isNot, 'food'),
    );
    expect(drawn().points.single.value, lessThan(expenses.length));
    await key(tester, .escape);
    expectOne(inPanel(find.text('Category is not Food')));
  });

  testWidgets('a date field gives a time axis and names the rows without a '
      'date', (tester) async {
    await ofExpenses(tester);
    kit.change(mutation(.addRow, block: kit.views.first.block, last: true));
    await choose(tester, 'Along', 'Date, one step per week');
    expect(
      (kit.nameOf(lastSet().group), lastSet().unit, lastSet().overTime),
      ('date', BridgeGroupUnit.week, false),
    );
    expectOne(find.byType(TimeChart));
    expectNone(find.byKey(const Key('chart Group by')));
    expectNone(find.byKey(const Key('chart Compare with')));
    expectOne(find.text('1 row has no date and is not shown'));
    await choose(tester, 'Along', 'None');
    expect(lastSet().group, isNull);
    expectNone(find.byType(TimeChart));
  });

  testWidgets('a Chart over time compares with an even line, keeps its '
      'picture while it is read again and starts a new day at midnight', (
    tester,
  ) async {
    await ofExpenses(tester);
    await choose(tester, 'Value', 'Sum of Amount');
    await choose(tester, 'Along', 'Time, one step per day');
    expect(
      (lastSet().overTime, lastSet().kind, lastSet().unit),
      (true, BridgeChartKind.line, BridgeGroupUnit.day),
    );
    expectOne(inPanel(find.text(overTimeNote)));
    await choose(tester, 'Compare with', 'An even line down to 0');
    expect(lastSet().even, isTrue);
    await tap(tester, find.byKey(const Key('chart Kind')));
    expectNone(find.text('Pie'));
    await tap(tester, find.text('Bar').last);
    expect((lastSet().kind, lastSet().overTime), (BridgeChartKind.bar, true));

    Future<void> until(String day) async {
      await tap(tester, find.byKey(const Key('chart To')));
      await tap(tester, find.text('A day…'));
      await tester.enterText(
        inside(find.byKey(const Key('date picker')), find.byType(TextField)),
        day,
      );
      await key(tester, .enter);
      expect(lastSet().to?.day, day);
    }

    await until('2099-12-31');
    expectOne(find.text('Nothing is known for this time'));
    final soon = isoDay(.now().add(const Duration(days: 40)));
    await until(soon);
    await choose(tester, 'Along', 'Time, one step per month');
    expect((lastSet().to?.day, lastSet().kind), (soon, BridgeChartKind.bar));

    final before = tester.widget<TimeChart>(find.byType(TimeChart)).chart;
    kit.core.deferReads(.chart);
    kit.change(mutation(.addRow, block: kit.views.first.block, last: true));
    await tester.pumpAndSettle();
    expect(
      tester.widget<TimeChart>(find.byType(TimeChart)).chart,
      same(before),
    );
    kit.core.resumeReads();
    await tester.pumpAndSettle();

    int reads() => kit.core.asked.where((ask) => ask.kind == .chart).length;
    final read = reads();
    await tester.pump(const Duration(days: 1, seconds: 2));
    await tester.pumpAndSettle();
    expect(reads(), greaterThan(read));
  });

  testWidgets('a value a formula computes is not offered over time', (
    tester,
  ) async {
    await ofExpenses(tester);
    kit.change(
      mutation(
        .addField,
        block: kit.views.first.block,
        last: true,
        text: 'Share',
        fieldKind: .formula,
      ),
    );
    await tester.pumpAndSettle();
    await choose(tester, 'Value', 'Sum of Share');
    await tap(tester, find.byKey(const Key('chart Along')));
    expectOne(find.text('Date, one step per day'));
    expectNone(find.text('Time, one step per day'));
    await tester.sendKeyEvent(.escape);
    await tester.pumpAndSettle();
    expectOne(inPanel(find.textContaining('need stored fields')));
    await choose(tester, 'Value', 'Count of rows');
    await choose(tester, 'Along', 'Time, one step per day');
    await tap(tester, find.byKey(const Key('chart Value')));
    expectNone(find.text('Sum of Share'));
    expectOne(find.text('Sum of Amount'));
  });

  testWidgets('a change made while the first picture is drawn is read again', (
    tester,
  ) async {
    await kit.show(tester, [TablePart(expenses), const ChartPart(barCount)]);
    final views = kit.views;
    final table = views.first.block;
    kit.core.deferReads(.chart);
    kit.change(
      mutation(
        .setChart,
        page: kit.page,
        block: views.last.block,
        chart: BridgeChartSetup(kind: .bar, table: table, value: .count),
      ),
    );
    await tester.pumpAndSettle();
    kit.change(mutation(.addRow, block: table, last: true));
    kit.core.resumeReads();
    await tester.pumpAndSettle();
    final summary = 'Bar chart: Expenses ${expenses.length + 1}';
    expectOne(
      inChart(
        find.byWidgetPredicate(
          (shown) => shown is Semantics && shown.properties.label == summary,
        ),
      ),
    );
  });

  testWidgets('filters set one after the other while the Chart is drawn are '
      'all kept', (tester) async {
    await ofExpenses(tester);
    await tap(tester, find.byKey(const Key('chart Filter')));
    final menu = find.byKey(const Key('table query menu'));
    await tap(tester, find.text('Add a filter'));
    await tap(tester, find.byKey(const Key('filter field')));
    await tap(tester, inside(menu, find.text('Category')));
    kit.core.deferReads(.chart);
    await tap(tester, inside(menu, find.text('Food')));
    await tap(tester, find.byKey(const Key('filter match')));
    await tap(tester, inside(menu, find.text('is not')));
    await tap(tester, inside(menu, find.text('Food')));
    kit.core.resumeReads();
    await tester.pumpAndSettle();
    final filter = lastSet().filters.single;
    expect(
      (filter.matches, kit.nameOf(filter.value?.text)),
      (BridgeMatch.isNot, 'food'),
    );
    expectOne(inPanel(find.text('Category is not Food')));
  });

  final tip = find.byKey(const Key('chart tip'));

  Future<void> told(WidgetTester tester) async {
    await tester.pumpAndSettle();
    await tester.pumpAndSettle(const Duration(milliseconds: 200));
  }

  Future<void> restOnToday(WidgetTester tester) async {
    final pointer = await tester.createGesture(kind: .mouse);
    await pointer.addPointer(location: .zero);
    addTearDown(pointer.removePointer);
    final plot = tester
        .widgetList<CustomPaint>(find.byType(CustomPaint))
        .map((paint) => paint.painter)
        .whereType<TimeChartPainter>()
        .single
        .plot;
    final today = Offset(plot.x(plot.scale.last + 0.5), 60);
    await pointer.moveTo(tester.getTopLeft(find.byType(TimeChart)) + today);
    await told(tester);
  }

  BridgeRow raise(double by) {
    final (table, amount) = (kit.views.first.block, kit.id('amount'));
    final moved = kit.core.ask(.rows, block: table).rows.first;
    final held = moved.cells.firstWhere((cell) => cell.field == amount);
    final number = held.value.number + by;
    kit.change(
      mutation(
        .setCell,
        block: table,
        row: moved.id,
        field: amount,
        cell: cell(.number, number: number),
      ),
    );
    return moved;
  }

  testWidgets('the tip of a day names the rows that moved the value and what '
      'changed', (tester) async {
    await ofExpenses(tester);
    await choose(tester, 'Value', 'Sum of Amount');
    await choose(tester, 'Along', 'Time, one step per day');
    await tap(tester, find.byKey(const Key('chart data')));
    kit.core.pass(const Duration(days: 1));
    raise(5);
    await tester.pumpAndSettle();
    bool asked() => kit.core.asked.any((ask) => ask.kind == .chartMoves);
    expect(asked(), isFalse);
    await restOnToday(tester);
    expectOne(inside(tip, find.text('+5')));
    expectOne(inside(tip, find.textContaining('Amount: 84.2 → 89.2')));
  });

  testWidgets('a tip never explains a newer state than the picture shows', (
    tester,
  ) async {
    await ofExpenses(tester);
    await choose(tester, 'Value', 'Sum of Amount');
    await choose(tester, 'Along', 'Time, one step per day');
    await tap(tester, find.byKey(const Key('chart data')));
    kit.core.pass(const Duration(days: 1));
    kit.change(mutation(.addRow, block: kit.views.first.block, last: true));
    await tester.pumpAndSettle();
    kit.core.deferReads(.chart);
    raise(5);
    await tester.pumpAndSettle();
    await restOnToday(tester);
    expectOne(inside(tip, find.textContaining('180.2')));
    expectNone(inside(tip, find.text('+5')));
    kit.core.resumeReads();
    await told(tester);
    expectOne(inside(tip, find.textContaining('185.2')));
    expectOne(inside(tip, find.text('+5')));
  });

  testWidgets('a tip shows the titles of today, also after a linked row was '
      'renamed', (tester) async {
    const project = BridgeField(
      id: 'project',
      name: 'Project',
      kind: .link,
      options: [],
      formula: '',
      link: 'projects',
    );
    BridgeRow named(String id, String name) => BridgeRow(
      id: id,
      cells: [
        BridgeFieldCell(
          field: 'title',
          value: cell(.text, text: name),
        ),
      ],
      computed: const [],
    );
    await kit.show(tester, [
      TablePart(
        [named('alpha', 'Alpha'), named('beta', 'Beta')],
        name: 'Projects',
        hidden: 'projects',
        fields: const [
          BridgeField(
            id: 'title',
            name: 'Title',
            kind: .text,
            options: [],
            formula: '',
          ),
        ],
      ),
      TablePart(expenses, fields: const [...expenseFields, project]),
      const ChartPart(barCount),
    ]);
    final projects = kit.id('projects');
    final [table, chart] = [for (final view in kit.views) view.block];
    BridgeCell linked(String id) => BridgeCell(
      kind: .links,
      number: 0,
      checked: false,
      files: const [],
      links: [BridgeLinkedRow(id: kit.id(id), name: '')],
    );
    void link(String id) => kit.change(
      mutation(
        .setCell,
        block: table,
        row: kit.id('r1'),
        field: kit.id('project'),
        cell: linked(id),
      ),
    );
    void rename(String name) => kit.change(
      mutation(
        .setCell,
        block: projects,
        row: kit.id('beta'),
        field: kit.id('title'),
        cell: cell(.text, text: name),
      ),
    );
    link('alpha');
    kit.change(
      mutation(
        .setChart,
        page: kit.page,
        block: chart,
        chart: BridgeChartSetup(
          kind: .line,
          table: table,
          value: .count,
          unit: .day,
          overTime: true,
          filters: [
            BridgeFilter(
              field: kit.id('project'),
              matches: .is_,
              value: linked('alpha'),
            ),
          ],
        ),
      ),
    );
    kit.core.pass(const Duration(days: 1));
    link('beta');
    await tester.pumpAndSettle();
    await restOnToday(tester);
    expectOne(inside(tip, find.text('Project: Alpha → Beta')));
    int read() => kit.core.asked.where((ask) => ask.kind == .chart).length;
    final before = read();
    for (final name in ['Gamma', 'Delta']) {
      rename(name);
      await told(tester);
      expectOne(inside(tip, find.text('Project: Alpha → $name')));
    }
    expect(read(), before);
  });
}
