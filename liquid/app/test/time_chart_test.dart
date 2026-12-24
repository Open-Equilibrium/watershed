import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:intl/intl.dart';
import 'package:liquid/src/rust/api/chart.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/theme/theme.dart';
import 'package:liquid/src/workspace/chart_tip.dart';
import 'package:liquid/src/workspace/time_chart.dart';
import 'package:liquid/src/workspace/zone.dart';

BridgeChart _chart(
  Map<String, double> points,
  BridgeChartAxis axis, {
  bool overTime = true,
}) => BridgeChart(
  setup: BridgeChartSetup(kind: .line, value: .count, overTime: overTime),
  points: [
    for (final MapEntry(:key, :value) in points.entries)
      BridgeChartPoint(label: key, value: value),
  ],
  axis: axis,
  columns: const [],
  usedBy: const [],
);

BridgeChartAxis _axis(
  List<String> steps, {
  BridgeGroupUnit unit = .day,
  double? even,
}) => BridgeChartAxis(
  unit: unit,
  steps: steps,
  undated: 0,
  cut: false,
  even: even,
);

void main() {
  final numbers = NumberFormat.decimalPattern('en_US')
    ..maximumFractionDigits = 1;
  const days = ['2026-01-04', '2026-01-05', '2026-01-06', '2026-01-07'];

  testWidgets('a Chart over time says the value and the even pace of the day '
      'under the pointer and asks for its rows only when the pointer rests', (
    tester,
  ) async {
    final axis = _axis(days, even: 30);
    final chart = _chart({days[1]: 30, days[2]: 12}, axis);
    final asked = <String>[];
    var picture = 0;
    Future<void> show(BridgeChart chart) => tester.pumpWidget(
      MaterialApp(
        theme: liquidTheme(.light),
        home: Center(
          child: SizedBox(
            width: 600,
            height: 180,
            child: TimeChart(
              picture: picture++,
              chart: chart,
              axis: axis,
              numbers: numbers,
              locale: 'en_US',
              fields: const [],
              moves: (step) async {
                asked.add(step);
                return const BridgeChartMoves(rows: [], more: 0);
              },
            ),
          ),
        ),
      ),
    );
    await show(chart);
    final pointer = await tester.createGesture(kind: .mouse);
    await pointer.addPointer(location: .zero);
    addTearDown(pointer.removePointer);
    final plot = tester
        .widgetList<CustomPaint>(find.byType(CustomPaint))
        .map((paint) => paint.painter)
        .whereType<TimeChartPainter>()
        .single
        .plot;
    final corner = tester.getTopLeft(find.byType(TimeChart));
    for (final (at, lines) in [
      (0, ['Jan 4, 2026: not known']),
      (1, ['Jan 5, 2026: 30', 'Even pace: 20']),
      (2, ['Jan 6, 2026: 12', 'Even pace: 10']),
      (3, ['Jan 7, 2026: not reached yet', 'Even pace: 0']),
    ]) {
      await pointer.moveTo(corner + Offset(plot.x(at + 0.5), 60));
      await tester.pump();
      final tip = find.descendant(
        of: find.byKey(const Key('chart tip')),
        matching: find.byType(Text),
      );
      final said = tester.widgetList<Text>(tip).map((text) => text.data);
      expect(said, lines);
    }
    expect(asked, isEmpty);
    Future<void> rest(int at, String told) async {
      await pointer.moveTo(corner + Offset(plot.x(at + 0.5), 60));
      await tester.pumpAndSettle(const Duration(milliseconds: 200));
      expect(find.text(told), findsOneWidget);
    }

    await rest(1, 'Start');
    await rest(2, 'No change');
    await rest(1, 'Start');
    expect(asked, [days[1], days[2]]);
    await show(_chart({days[1]: 30, days[2]: 11}, axis));
    await rest(1, 'Start');
    expect(asked, [days[1], days[2], days[1]]);
    final tip = tester.getRect(find.byType(ChartTip));
    expect(tip.left, greaterThan(corner.dx + plot.x(2)));
    await rest(2, 'No change');
    expect(
      tester.getRect(find.byType(ChartTip)).right,
      lessThan(corner.dx + plot.x(2)),
    );
    expect(plot.scale.end, '12 left');
    expect(
      plot.scale.summary,
      'Jan 5, 2026: 30, to Jan 6, 2026: 12. The even pace would be 10',
    );
  });

  testWidgets('the tip of a narrow Chart stands beside its day while the '
      'window has room there', (tester) async {
    final axis = _axis(days);
    final chart = _chart({for (final day in days) day: 3}, axis);
    final pointer = await tester.createGesture(kind: .mouse);
    await pointer.addPointer(location: .zero);
    addTearDown(pointer.removePointer);
    for (final (side, at) in [
      (Alignment.centerLeft, 1),
      (Alignment.centerRight, 2),
    ]) {
      await tester.pumpWidget(
        MaterialApp(
          theme: liquidTheme(.light),
          home: Align(
            alignment: side,
            child: SizedBox(
              width: 300,
              height: 180,
              child: TimeChart(
                picture: 0,
                chart: chart,
                axis: axis,
                numbers: numbers,
                locale: 'en_US',
                fields: const [],
                moves: (_) async => null,
              ),
            ),
          ),
        ),
      );
      final plot = tester
          .widgetList<CustomPaint>(find.byType(CustomPaint))
          .map((paint) => paint.painter)
          .whereType<TimeChartPainter>()
          .single
          .plot;
      final corner = tester.getTopLeft(find.byType(TimeChart));
      await pointer.moveTo(corner + Offset(plot.x(at + 0.5), 60));
      await tester.pumpAndSettle();
      final tip = tester.getRect(find.byType(ChartTip));
      final day = (corner.dx + plot.x(at), corner.dx + plot.x(at + 1));
      expect(
        tip.left >= day.$2 || tip.right <= day.$1,
        isTrue,
        reason: '$side',
      );
      expect(tip.left >= 0 && tip.right <= 800, isTrue, reason: '$side');
    }
  });

  test('weeks and months are named, and a step without a value stays open', () {
    TimeScale scale(BridgeGroupUnit unit, List<String> steps) {
      final axis = _axis(steps, unit: unit);
      final chart = _chart(
        {steps.first: 1, steps.last: 3},
        axis,
        overTime: false,
      );
      return TimeScale(chart, axis, numbers, 'en_US');
    }

    final months = scale(.month, ['2025-11-01', '2025-12-01', '2026-01-01']);
    expect(
      [for (var at = 0; at < 3; at++) months.short(at)],
      ['Nov 2025', 'Dec', 'Jan 2026'],
    );
    expect((months.long(1), months.said(1)), ('December 2025', 'no value'));
    expect(months.end, '3');
    final weeks = scale(.week, ['2026-01-05', '2026-01-12']);
    expect((weeks.short(1), weeks.long(1)), ('Jan 12', 'Week of Jan 12, 2026'));
  });

  test('the offsets of a time zone change at the second the clocks do', () {
    final spring = DateTime.utc(2026, 3, 29, 1).millisecondsSinceEpoch ~/ 1000;
    final autumn = DateTime.utc(2026, 10, 25, 1).millisecondsSinceEpoch ~/ 1000;
    final found = zoneOffsets(
      .utc(2026, 6),
      (at) => at >= spring && at < autumn ? 7200 : 3600,
    );
    expect(
      [for (final offset in found.skip(1)) (offset.from, offset.seconds)],
      [(spring, 7200), (autumn, 3600)],
    );
    expect(found.first.seconds, 3600);
  });
}
