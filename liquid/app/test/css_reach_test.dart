import 'dart:ui';

import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/workspace/css/css_path.dart';
import 'package:liquid/src/workspace/css/css_reach.dart';

void main() {
  test('a curve reaches as far as its line and not as far as its handles', () {
    for (final d in [
      'M60 110 C-10 90 -10 30 60 8 C130 30 130 90 60 110Z',
      'M10 10 q50 90 100 0 t100 0 T10 60',
      'M10 80 C40 10 65 10 95 80 S150 150 180 80',
      for (final flags in ['0 0', '0 1', '1 0', '1 1'])
        for (final turn in [0, 30, -75, 200]) ...[
          'M100 100 A60 25 $turn $flags 130 90',
          'M100 100 a10 5 $turn $flags -90 40',
        ],
    ]) {
      final reach = Reach();
      final path = svgPath(d, reach: reach);
      final seen = Reach();
      for (final metric in path.computeMetrics()) {
        final points = [
          for (var i = 0; i <= 2000; i++)
            metric.getTangentForOffset(metric.length * i / 2000)!.position,
        ];
        for (var i = 1; i < points.length; i++) {
          seen.curve([points[i - 1], points[i]]);
        }
      }
      final (got, want) = (reach.box, seen.box);
      for (final (a, b) in [
        (got.left, want.left),
        (got.top, want.top),
        (got.right, want.right),
        (got.bottom, want.bottom),
      ]) {
        expect(a, closeTo(b, 0.05), reason: d);
      }
    }
  });
}
