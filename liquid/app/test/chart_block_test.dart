import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/calculation.dart';
import 'package:liquid/src/rust/api/chart.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/workspace/chart_block.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'focus_kit.dart';
import 'page_kit.dart';

void main() {
  final kit = PageKit();
  final panel = find.byKey(const Key('chart panel'));
  Finder inPanel(Finder finder) => inside(panel, finder);
  Finder inChart(Finder finder) => inside(find.byType(ChartBlock), finder);
  const barCount = BridgeChartSetup(
    kind: BridgeChartKind.bar,
    value: BridgeChartValue.count,
  );

  BridgeChartSetup lastSet() =>
      kit.applied(BridgeMutationKind.setChart).last.chart!;

  testWidgets('/chart adds a Chart; its panel picks the data', (tester) async {
    await kit.show(tester, [TablePart(expenses), const TextPart('')]);
    await tester.tap(section(0));
    await tester.pump();
    await typeIn(tester, '/');
    await typeIn(tester, 'chart');
    await key(tester, LogicalKeyboardKey.enter);
    expect(
      kit.fake.views[kit.page]!.map((view) => view.kind),
      contains(BridgeBlockKind.chart),
    );
    expectOne(inChart(find.text('Choose data')));

    await tap(tester, find.byKey(const Key('chart data')));
    expectOne(inPanel(find.text('Used by')));
    await tap(tester, find.byKey(const Key('chart From')));
    await tap(tester, find.text('Expenses · Table'));
    final table = kit.fake.views[kit.page]!.first.block;
    expect(lastSet().table, table);
    expect(inPanel(find.text('Table')), findsWidgets, reason: 'Uses');

    await tap(tester, find.byKey(const Key('chart Group by')));
    await tap(tester, find.text('Category').last);
    expect(lastSet().group, 'category');
    await tap(tester, find.byKey(const Key('chart Value')));
    await tap(tester, find.text('Sum of Amount'));
    expect(
      (lastSet().value, lastSet().field, lastSet().group),
      (BridgeChartValue.sum, 'amount', 'category'),
    );
  });

  testWidgets('a Chart setting chosen before the chart reloads keeps the '
      'earlier one', (tester) async {
    await kit.show(tester, [
      TablePart(expenses),
      const ChartPart(barCount, [BridgeChartPoint(label: 'Home', value: 1)]),
    ]);
    final views = kit.fake.views[kit.page]!;
    await kit.workspace.apply(
      mutation(
        BridgeMutationKind.setChart,
        page: kit.page,
        block: views.last.block,
        chart: BridgeChartSetup(
          kind: BridgeChartKind.bar,
          table: views.first.block,
          value: BridgeChartValue.count,
        ),
      ),
    );
    await tester.pumpAndSettle();
    await tap(tester, find.byKey(const Key('chart data')));
    kit.fake.deferReads(BridgeQueryKind.chart);
    await tap(tester, find.byKey(const Key('chart Group by')));
    await tap(tester, find.text('Category').last);
    await tap(tester, find.byKey(const Key('chart kind')));
    await tap(tester, find.text('Pie'));
    kit.fake.resumeReads();
    await tester.pumpAndSettle();
    expect(
      (lastSet().kind, lastSet().group),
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
    kit.fake.deferReads(BridgeQueryKind.chart);
    await chooseKind(tester, 'Pie');
    await chooseKind(tester, 'Bar');
    kit.fake.resumeReads();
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
    final written = kit.applied(BridgeMutationKind.setChart).length;
    for (final (field, choice) in [
      ('From', 'Expenses · Table'),
      ('Group by', 'Category'),
      ('Value', 'Count of rows'),
      ('Kind', 'Bar'),
    ]) {
      await tap(tester, find.byKey(Key('chart $field')));
      await tap(tester, find.text(choice).last);
    }
    expect(kit.applied(BridgeMutationKind.setChart), hasLength(written));
    expect(lastSet().group, 'category');
  });

  Future<void> lineChartOf(WidgetTester tester, String title) async {
    await kit.show(tester, [
      CalculationPart(const [
        BridgeLineSetup(
          label: 'Rent',
          formula: '900',
          style: BridgeLineStyle.plain,
        ),
      ], title: title),
      const ChartPart(barCount, [BridgeChartPoint(label: 'Rent', value: 900)]),
    ]);
    final views = kit.fake.views[kit.page]!;
    await kit.workspace.apply(
      mutation(
        BridgeMutationKind.setChart,
        page: kit.page,
        block: views.last.block,
        chart: BridgeChartSetup(
          kind: BridgeChartKind.line,
          page: kit.page,
          block: views.first.block,
          value: BridgeChartValue.count,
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
        BridgeLineSetup(
          label: 'Rent',
          formula: '900',
          style: BridgeLineStyle.plain,
        ),
      ], title: 'Budget'),
      const ChartPart(barCount, []),
    ]);
    final views = kit.fake.views[kit.page]!;
    kit.fake.chartReaders[views.last.block] = [
      BridgeResource(kind: BridgeResourceKind.table, block: views.first.block),
      BridgeResource(
        kind: BridgeResourceKind.block,
        page: kit.page,
        block: views[1].block,
      ),
    ];
    await kit.workspace.apply(
      mutation(
        BridgeMutationKind.setChart,
        page: kit.page,
        block: views.last.block,
        chart: barCount,
      ),
    );
    await tester.pumpAndSettle();
    await tap(tester, find.byKey(const Key('chart data')));
    expectOne(inPanel(find.text('Expenses')));
    expectOne(inPanel(find.text('Budget')));
    expectNone(inPanel(find.textContaining('appears here')));
  });

  testWidgets('a Chart that was never read keeps its saved setup', (
    tester,
  ) async {
    const saved = BridgeChartSetup(
      kind: BridgeChartKind.line,
      group: 'category',
      value: BridgeChartValue.sum,
      field: 'amount',
    );
    await kit.show(
      tester,
      before: () => kit.fake.refuseNextQuery = BridgeQueryKind.chart,
      [const ChartPart(saved, [])],
    );
    kit.fake.refuseNextQuery = BridgeQueryKind.chart;
    for (final shown in ['Bar', 'Line']) {
      await chooseKind(tester, 'Pie');
      expect(kit.applied(BridgeMutationKind.setChart), isEmpty);
      expectOne(inside(find.byKey(const Key('chart kind')), find.text(shown)));
    }
    await chooseKind(tester, 'Pie');
    expect(
      (lastSet().kind, lastSet().group, lastSet().field),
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
    final gate = kit.fake.gate = Completer();
    await tap(tester, find.byKey(const Key('chart Group by')));
    await tap(tester, find.text('Category').last);
    kit.fake.refuseQueries = 'refused';
    await chooseKind(tester, 'Pie');
    kit.fake.gate = null;
    gate.complete();
    await tester.pumpAndSettle();
    kit.fake.refuseQueries = null;
    expect(
      (lastSet().kind, lastSet().group),
      (BridgeChartKind.bar, 'category'),
    );
  });
}
