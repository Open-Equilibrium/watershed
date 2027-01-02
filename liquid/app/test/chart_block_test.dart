import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/chart.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/rust/third_party/liquid_core.dart';
import 'package:liquid/src/workspace/chart_block.dart';
import 'package:liquid/src/workspace/chart_painter.dart';
import 'package:liquid/src/workspace/condition_editor.dart';
import 'package:liquid/src/workspace/time_chart.dart';
import 'package:liquid/src/workspace/workspace_state.dart' show OpenPage;

import 'condition_kit.dart';
import 'core_kit.dart';
import 'focus_kit.dart';

void main() {
  final kit = CoreKit();

  final panel = find.byKey(const Key('chart panel'));

  const barCount = BridgeChartSetup(kind: .bar, value: .count);

  final tip = find.byKey(const Key('chart tip'));

  Finder inPanel(Finder finder) => inside(panel, finder);

  Finder inChart(Finder finder) => inside(find.byType(ChartBlock), finder);

  testWidgets('the data panel opens by its button and Escape closes it', (
    tester,
  ) async {
    await kit.show(tester, const [ChartPart(barCount)]);
    final button = find.byKey(const Key('chart data'));
    await tap(tester, button);
    final opening = tester.getRect(button);
    final shown = tester.getRect(panel);
    expect(shown.top - opening.bottom, inInclusiveRange(0, 8));
    expect(shown.left, lessThanOrEqualTo(opening.right));
    expect(shown.right, greaterThanOrEqualTo(opening.left));
    await tap(tester, inPanel(find.byType(Text)).first);
    await tester.sendKeyEvent(.escape);
    await tester.pumpAndSettle();
    expect(panel, findsNothing);
  });

  testWidgets('an overflowing pie stays visible with its group count', (
    tester,
  ) async {
    await kit.show(tester, [
      TablePart([
        for (var i = 1; i <= 105; i++)
          rowWith('r$i', {'name': cell(.text, text: 'Item $i')}),
      ], hidden: 'expenses'),
      const ChartPart(
        BridgeChartSetup(kind: .pie, value: .count, group: 'name'),
      ),
    ]);
    expectOne(inChart(find.textContaining(RegExp(r'\b100\D+105\b'))));
    final pie = tester
        .widgetList<CustomPaint>(inChart(find.byType(CustomPaint)))
        .map((paint) => paint.painter)
        .whereType<ChartPainter>()
        .single;
    expect(pie.points, hasLength(100));
  });

  BridgeChartSetup lastSet() => kit.applied(.setChart).last.chart!;

  Future<void> chooseKind(WidgetTester tester, String kind) async {
    await tap(tester, find.byKey(const Key('chart kind')));
    await tap(tester, find.text(kind).last);
  }

  Finder expensesChoice() =>
      find.text('Expenses · Table · ${kit.core.areas.single.name} › Untitled');

  Future<void> ofExpenses(WidgetTester tester) async {
    await kit.show(tester, [TablePart(expenses), ChartPart(barCount)]);
    await tap(tester, find.byKey(const Key('chart data')));
    await tap(tester, find.byKey(const Key('chart Rows from')));
    await tap(tester, expensesChoice().last);
  }

  Future<void> choose(WidgetTester tester, String field, String choice) async {
    await tap(tester, find.byKey(Key('chart $field')));
    await tap(tester, find.text(choice).last);
  }

  Future<void> told(WidgetTester tester) async {
    await tester.pumpAndSettle();
    await tester.pumpAndSettle(const Duration(milliseconds: 200));
  }

  TimePlot plotOf(WidgetTester tester) => tester
      .widgetList<CustomPaint>(find.byType(CustomPaint))
      .map((paint) => paint.painter)
      .whereType<TimeChartPainter>()
      .single
      .plot;

  Future<void> restOnToday(WidgetTester tester) async {
    final pointer = await tester.createGesture(kind: .mouse);
    await pointer.addPointer(location: .zero);
    addTearDown(pointer.removePointer);
    final plot = plotOf(tester);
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

  Future<void> showTime(WidgetTester tester) async {
    await ofExpenses(tester);
    await choose(tester, 'Value', 'Sum of Amount');
    await choose(tester, 'Along', 'Time, one step per day');
    await tap(tester, keyed('chart data').hitTestable());
  }

  for (final focused in ['none', 'chart']) {
    testWidgets('Alt Left returns with focus on $focused', (tester) async {
      await showTime(tester);
      final area = kit.core.areas.single.id;
      final other = kit.change(
        mutation(.createPage, area: area, text: 'Other'),
      );
      kit.workspace.open.value = OpenPage(area, other.page!);
      await tester.pumpAndSettle();
      kit.workspace.open.value = OpenPage(area, kit.page);
      await tester.pumpAndSettle();
      await tabTo(tester, find.byType(TimeChart));
      expectOne(tip);
      if (focused == 'none') {
        FocusManager.instance.primaryFocus?.unfocus();
        await tester.pumpAndSettle();
      }
      await chord(tester, .altLeft, .arrowLeft);
      expect(kit.workspace.open.value?.page, other.page);
    }, variant: TargetPlatformVariant.only(.linux));
  }

  testWidgets('arrow keys show the tip and give a spoken intermediate value', (
    tester,
  ) async {
    await showTime(tester);
    for (var i = 0; i < 2; i++) {
      kit.core.pass(const Duration(days: 1));
      raise(5);
      await tester.pumpAndSettle();
    }
    await tabTo(tester, find.byType(TimeChart));
    expectOne(tip);
    final heard = heardAnnouncements();
    await key(tester, .arrowRight);
    final scale = plotOf(tester).scale;
    final step = scale.first + 1;
    expect(step, lessThan(scale.last));
    expect(
      heard.single,
      allOf(contains(scale.long(step)), contains(scale.said(step))),
    );
    await key(tester, .tab);
    expectNone(tip);
  });

  testWidgets('/chart adds a Chart; its panel picks the data', (tester) async {
    await kit.show(tester, [TablePart(expenses), const TextPart('')]);
    await tapAndPump(tester, section(0));
    await typeIn(tester, '/');
    await typeIn(tester, 'chart');
    await key(tester, .enter);
    expect(kit.views.map((view) => view.kind), contains(BridgeBlockKind.chart));
    expectOne(inChart(find.text('Choose data')));

    await tap(tester, find.byKey(const Key('chart data')));
    expectOne(inPanel(find.text('Used by')));
    await tap(tester, find.byKey(const Key('chart Rows from')));
    await tap(tester, expensesChoice());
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

  testWidgets('a Chart that was never read keeps its saved setup', (
    tester,
  ) async {
    await kit.show(tester, before: () => kit.core.refuseNextQuery = .chart, [
      const ChartPart(BridgeChartSetup(kind: .line, value: .count)),
    ]);
    await chooseKind(tester, 'Pie');
    expect(kit.applied(.setChart), isEmpty);
  });

  testWidgets('a choice is refused when the Chart cannot be read again', (
    tester,
  ) async {
    await kit.show(tester, [TablePart(expenses), const ChartPart(barCount)]);
    await tap(tester, find.byKey(const Key('chart data')));
    await tap(tester, find.byKey(const Key('chart Rows from')));
    await tap(tester, expensesChoice().last);
    final gate = kit.core.gate = Completer();
    await tap(tester, find.byKey(const Key('chart Group by')));
    await tap(tester, find.text('Category').last);
    kit.core.refuseQueries = 'refused';
    await chooseKind(tester, 'Pie');
    kit.core.gate = null;
    await letArrive(tester, gate);
    kit.core.refuseQueries = null;
    expect(
      (lastSet().kind, kit.nameOf(lastSet().group)),
      (ChartKind.bar, 'category'),
    );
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
    expectTexts(['Sum of Amount'], none: ['Sum of Share']);
  });

  testWidgets('filters set one after the other while the Chart is drawn are '
      'all kept', (tester) async {
    await ofExpenses(tester);
    await tap(tester, find.byKey(const Key('chart Filter')));
    await pickField(tester, 'Category');
    kit.core.deferReads(.chart);
    await pickValue(tester, 'Food');
    await pressShown(
      tester,
      conditionPart('test', 0, inPanel(find.byType(Conditions))),
    );
    await pickTest(tester, 'is not');
    kit.core.resumeReads();
    await tester.pumpAndSettle();
    final filter = lastSet().filters.single;
    expect(
      (filter.matches, kit.nameOf(filter.value?.text)),
      (BridgeMatch.isNot, 'food'),
    );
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
    await tap(tester, find.byKey(const Key('chart data')).hitTestable());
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
}
