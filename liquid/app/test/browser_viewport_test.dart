import 'dart:ui';

import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/browser/browser_viewport.dart';

void main() {
  test('a drag follows its edge within the panel and device limits', () {
    const west = DeviceResizeEdge.west;
    const east = DeviceResizeEdge.east;
    const corner = DeviceResizeEdge.southEast;

    void drag(
      DeviceResizeEdge edge,
      Offset delta,
      (int, int) expected, {
      (int, int) start = (1024, 1366),
      Size panel = const Size(880, 600),
      double? ratio,
      double scale = 1,
    }) {
      final result = resizeFromRail(
        (width: start.$1, height: start.$2),
        delta,
        panel,
        edge,
        aspectRatio: ratio,
        scale: scale,
      );
      expect(
        (result.width, result.height),
        expected,
        reason: '$edge from $start by $delta in $panel at ratio $ratio',
      );
    }

    drag(west, const Offset(60, 0), (964, 1366));
    drag(west, const Offset(60, 0), (784, 1366), scale: 0.5);
    drag(east, const Offset(60, 0), (1264, 1366), scale: 0.5);
    drag(west, const Offset(-60, 0), (1024, 1366), start: (964, 1366));
    drag(west, const Offset(200, 0), (768, 1366));
    drag(east, const Offset(-60, 0), (964, 1366));
    drag(east, const Offset(30, 0), (1054, 1366));
    drag(DeviceResizeEdge.south, const Offset(0, -60), (1024, 1306));
    for (final (edge, dx) in [(east, 50.0), (west, -50.0)]) {
      drag(
        edge,
        Offset(dx, 0),
        (400, 400),
        start: (300, 400),
        panel: const Size(500, 400),
      );
    }
    drag(
      corner,
      const Offset(200, 0),
      (960, 720),
      start: (640, 480),
      ratio: 4 / 3,
    );
    drag(
      corner,
      const Offset(0, 120),
      (880, 660),
      start: (640, 480),
      ratio: 4 / 3,
    );
    drag(
      east,
      const Offset(200, 0),
      (3840, 500),
      start: (3800, 500),
      panel: const Size(4000, 600),
    );
    drag(
      east,
      const Offset(1000, 0),
      (3317, 2500),
      start: (3000, 2500),
      panel: const Size(4000, 2600),
    );
  });

  test('the typed axis keeps the ratio within dimension and pixel limits', () {
    for (final (desired, ratio, byWidth, expected) in [
      (800, 4 / 3, true, (800, 600)),
      (100, 1.0, true, (240, 240)),
      (240, 3.0, true, (720, 240)),
      (3840, 1.0, true, (2880, 2880)),
      (600, 4 / 3, false, (800, 600)),
      (3840, 4 / 3, false, (3325, 2494)),
      (3840, 0.5, false, (1920, 3840)),
      (100, 1.0, false, (240, 240)),
    ]) {
      final size = sizeAtAspectRatio(
        desired.toDouble(),
        ratio,
        byWidth: byWidth,
      );
      expect(
        (size.width, size.height),
        expected,
        reason: 'byWidth=$byWidth, desired=$desired, ratio=$ratio',
      );
    }
  });
}
