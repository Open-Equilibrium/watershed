import 'package:flutter_test/flutter_test.dart';
import 'package:intl/intl.dart';
import 'package:liquid/src/rust/api/chart.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/rust/third_party/liquid_core.dart';
import 'package:liquid/src/workspace/time_chart.dart';

BridgeChart _chart(
  Map<String, double> points,
  BridgeChartAxis axis, {
  bool overTime = true,
}) => BridgeChart(
  setup: BridgeChartSetup(kind: .line, value: .count, overTime: overTime),
  points: [
    for (final MapEntry(:key, :value) in points.entries)
      ChartPoint(label: key, value: value),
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
}
