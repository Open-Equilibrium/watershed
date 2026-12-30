import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/chart.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/rust/third_party/liquid_core.dart';
import 'package:liquid/src/workspace/chart_block.dart';
import 'package:liquid/src/workspace/time_chart.dart';

import 'core_kit.dart';
import 'focus_kit.dart';

void main() {
  final kit = CoreKit();

  final panel = find.byKey(const Key('chart panel'));

  const barCount = BridgeChartSetup(kind: .bar, value: .count);

  final tip = find.byKey(const Key('chart tip'));

  Finder inPanel(Finder finder) => inside(panel, finder);

  Finder inChart(Finder finder) => inside(find.byType(ChartBlock), finder);

  BridgeChartSetup lastSet() => kit.applied(.setChart).last.chart!;

  Future<void> chooseKind(WidgetTester tester, String kind) async {
    await tap(tester, find.byKey(const Key('chart kind')));
    await tap(tester, find.text(kind).last);
  }

  Future<void> lineChartOf(WidgetTester tester, String title) async {
    await kit.show(tester, [
      CalculationPart(const [
        LineSetup(label: 'Rent', formula: '900', style: .plain),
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
    expect(inPanel(find.text('Expenses')), findsNWidgets(2));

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

    final written = kit.applied(.setChart).length;
    await tap(tester, find.byKey(const Key('chart Group by')));
    await tap(tester, find.text('Category').last);
    expect(kit.applied(.setChart), hasLength(written));
  });

  testWidgets('a kind chosen back before the earlier choice is saved wins', (
    tester,
  ) async {
    await kit.show(tester, [const ChartPart(barCount)]);
    kit.core.deferReads(.chart);
    await chooseKind(tester, 'Pie');
    await chooseKind(tester, 'Bar');
    kit.core.resumeReads();
    await tester.pumpAndSettle();
    expect(lastSet().kind, ChartKind.bar);
    expectOne(inChart(find.text('Bar')));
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
        LineSetup(label: 'Rent', formula: '900', style: .plain),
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
        lineSetup: LineSetup(
          label: 'Rent',
          formula: 'SUM($chart)',
          style: .plain,
        ),
      ),
    );
    await tester.pumpAndSettle();
    expectOne(inPanel(find.text('Expenses')));
    expectOne(inPanel(find.text('Table')));
    expectOne(inPanel(find.textContaining('Calculation · ')));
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
    await kit.show(tester, before: () => kit.core.refuseNextQuery = .chart, [
      const ChartPart(BridgeChartSetup(kind: .line, value: .count)),
    ]);
    await chooseKind(tester, 'Pie');
    expect(kit.applied(.setChart), isEmpty);
  });

  testWidgets('another time step keeps the chosen end date', (tester) async {
    await ofExpenses(tester);
    await choose(tester, 'Along', 'Time, one step per day');
    await choose(tester, 'To', 'A day…');
    await tester.enterText(
      inside(find.byKey(const Key('date picker')), find.byType(TextField)),
      '2099-12-31',
    );
    await key(tester, .enter);
    await choose(tester, 'Along', 'Time, one step per month');
    expect(lastSet().to?.day, '2099-12-31');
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
      (ChartKind.bar, 'category'),
    );
  });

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
    final table = kit.views.first.block;
    kit.core.deferReads(.chart);
    kit.change(
      mutation(
        .setChart,
        page: kit.page,
        block: kit.views.last.block,
        chart: BridgeChartSetup(kind: .bar, table: table, value: .count),
      ),
    );
    await tester.pumpAndSettle();
    kit.change(mutation(.addRow, block: table, last: true));
    kit.core.resumeReads();
    await tester.pumpAndSettle();
    expectOne(
      inChart(
        find.byWidgetPredicate(
          (shown) =>
              shown is Semantics &&
              shown.properties.label == 'Bar chart: Expenses 3',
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
  });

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
    raise(2);
    await told(tester);
    expectOne(inside(tip, find.textContaining('Amount: 84.2 → 91.2')));
  });

  testWidgets('a setting chosen before the chart reloads keeps the earlier '
      'one', (tester) async {
    await ofExpenses(tester);
    kit.core.deferReads(.chart);
    await choose(tester, 'Group by', 'Category');
    await chooseKind(tester, 'Pie');
    kit.core.resumeReads();
    await tester.pumpAndSettle();
    expect(
      (lastSet().kind, kit.nameOf(lastSet().group)),
      (ChartKind.pie, 'category'),
    );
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
    expectNone(inside(tip, find.text('+5')));
    kit.core.resumeReads();
  });

  testWidgets('a tip follows the rename of a linked row', (tester) async {
    await kit.show(tester, [
      TablePart(
        [namedRow(7), namedRow(8)],
        name: 'Projects',
        hidden: 'projects',
        fields: [expenseFields.first],
      ),
      TablePart(
        expenses,
        fields: const [
          ...expenseFields,
          BridgeField(
            id: 'project',
            name: 'Project',
            kind: .link,
            options: [],
            formula: '',
            link: 'projects',
          ),
        ],
      ),
      const ChartPart(barCount),
    ]);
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
    link('r7');
    final filter = BridgeFilter(
      field: kit.id('project'),
      matches: .is_,
      value: linked('r7'),
    );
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
          filters: [filter],
        ),
      ),
    );
    kit.core.pass(const Duration(days: 1));
    link('r8');
    await tester.pumpAndSettle();
    await restOnToday(tester);
    kit.change(
      mutation(
        .setCell,
        block: kit.id('projects'),
        row: kit.id('r8'),
        field: kit.id('name'),
        cell: cell(.text, text: 'Gamma'),
      ),
    );
    await told(tester);
    expectOne(inside(tip, find.text('Project: Row 7 → Gamma')));
  });
}
