import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/calculation.dart';
import 'package:liquid/src/rust/api/chart.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/workspace/chart_block.dart';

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
    await tap(tester, find.byKey(const Key('chart From')));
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
    await kit.show(tester, [
      TablePart(expenses),
      const ChartPart(barCount, [BridgeChartPoint(label: 'Home', value: 1)]),
    ]);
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
    await kit.show(tester, [
      const ChartPart(barCount, [BridgeChartPoint(label: 'Home', value: 1)]),
    ]);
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
    await kit.show(tester, [
      TablePart(expenses),
      const ChartPart(barCount, [BridgeChartPoint(label: 'Home', value: 1)]),
    ]);
    await tap(tester, find.byKey(const Key('chart data')));
    for (final (field, choice) in [
      ('From', 'Expenses · Table'),
      ('Group by', 'Category'),
    ]) {
      await tap(tester, find.byKey(Key('chart $field')));
      await tap(tester, find.text(choice).last);
    }
    final written = kit.applied(.setChart).length;
    for (final (field, choice) in [
      ('From', 'Expenses · Table'),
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
      const ChartPart(barCount, [BridgeChartPoint(label: 'Rent', value: 900)]),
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
      const ChartPart(barCount, []),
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
      const ChartPart(saved, []),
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
    await kit.show(tester, [
      TablePart(expenses),
      const ChartPart(barCount, [BridgeChartPoint(label: 'Home', value: 1)]),
    ]);
    await tap(tester, find.byKey(const Key('chart data')));
    await tap(tester, find.byKey(const Key('chart From')));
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
}
