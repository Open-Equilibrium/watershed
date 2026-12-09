import 'dart:ui';

import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/browser/browser_viewport.dart';

void main() {
  const panel = Size(880, 600);

  test('a drag moves its edge with the pointer, within the panel and the '
      'device limits', () {
    final cases =
        <
          ({
            String name,
            DeviceSize start,
            Offset pointer,
            DeviceResizeEdge edge,
            double? ratio,
            Size available,
            DeviceSize want,
          })
        >[
          (
            name: 'a west drag inward shrinks a frame larger than the panel',
            start: (width: 1024, height: 1366),
            pointer: Offset(60, 0),
            edge: DeviceResizeEdge.west,
            ratio: null,
            available: panel,
            want: (width: 964, height: 1366),
          ),
          (
            name: 'a west drag back outward restores it',
            start: (width: 964, height: 1366),
            pointer: Offset(-60, 0),
            edge: DeviceResizeEdge.west,
            ratio: null,
            available: panel,
            want: (width: 1024, height: 1366),
          ),
          (
            name: 'a west drag far past the panel turns back',
            start: (width: 1024, height: 1366),
            pointer: Offset(200, 0),
            edge: DeviceResizeEdge.west,
            ratio: null,
            available: panel,
            want: (width: 768, height: 1366),
          ),
          (
            name: 'an east drag inward shrinks a frame larger than the panel',
            start: (width: 1024, height: 1366),
            pointer: Offset(-60, 0),
            edge: DeviceResizeEdge.east,
            ratio: null,
            available: panel,
            want: (width: 964, height: 1366),
          ),
          (
            name: 'an east drag outward grows it',
            start: (width: 1024, height: 1366),
            pointer: Offset(30, 0),
            edge: DeviceResizeEdge.east,
            ratio: null,
            available: panel,
            want: (width: 1054, height: 1366),
          ),
          (
            name: 'a south drag inward shrinks a frame taller than the panel',
            start: (width: 1024, height: 1366),
            pointer: Offset(0, -60),
            edge: DeviceResizeEdge.south,
            ratio: null,
            available: panel,
            want: (width: 1024, height: 1306),
          ),
          (
            name:
                'an east drag grows a frame smaller than the panel from its '
                'centre',
            start: (width: 300, height: 400),
            pointer: Offset(50, 0),
            edge: DeviceResizeEdge.east,
            ratio: null,
            available: const Size(500, 400),
            want: (width: 400, height: 400),
          ),
          (
            name: 'a west drag on a frame smaller than the panel is mirrored',
            start: (width: 300, height: 400),
            pointer: Offset(-50, 0),
            edge: DeviceResizeEdge.west,
            ratio: null,
            available: const Size(500, 400),
            want: (width: 400, height: 400),
          ),
          (
            name: 'a corner drag under the ratio keeps the ratio',
            start: (width: 640, height: 480),
            pointer: Offset(200, 0),
            edge: DeviceResizeEdge.southEast,
            ratio: 4 / 3,
            available: const Size(880, 600),
            want: (width: 960, height: 720),
          ),
          (
            name:
                'a height drag under the ratio sets the width from the height',
            start: (width: 640, height: 480),
            pointer: Offset(0, 120),
            edge: DeviceResizeEdge.southEast,
            ratio: 4 / 3,
            available: const Size(880, 600),
            want: (width: 880, height: 660),
          ),
          (
            name: 'a drag past the device maximum stops at 3840 pixels',
            start: (width: 3800, height: 500),
            pointer: Offset(200, 0),
            edge: DeviceResizeEdge.east,
            ratio: null,
            available: const Size(4000, 600),
            want: (width: 3840, height: 500),
          ),
          (
            name: 'a drag past the pixel area limit trims the dragged side',
            start: (width: 3000, height: 2500),
            pointer: Offset(1000, 0),
            edge: DeviceResizeEdge.east,
            ratio: null,
            available: const Size(4000, 2600),
            want: (width: 3317, height: 2500),
          ),
        ];
    for (final c in cases) {
      expect(
        resizeFromRail(
          c.start,
          c.pointer,
          c.available,
          c.edge,
          aspectRatio: c.ratio,
        ),
        c.want,
        reason: c.name,
      );
    }
  });

  test('a size at an aspect ratio is set from the typed axis and keeps the '
      'ratio within the limits', () {
    final cases =
        <
          ({
            String name,
            double desired,
            double ratio,
            bool byWidth,
            DeviceSize want,
          })
        >[
          (
            name: 'a typed width sets the height',
            desired: 800,
            ratio: 4 / 3,
            byWidth: true,
            want: (width: 800, height: 600),
          ),
          (
            name: 'a typed width below the minimum is raised to it',
            desired: 100,
            ratio: 1,
            byWidth: true,
            want: (width: 240, height: 240),
          ),
          (
            name: 'a wide ratio keeps the height at the minimum',
            desired: 240,
            ratio: 3,
            byWidth: true,
            want: (width: 720, height: 240),
          ),
          (
            name: 'a square is limited by the pixel area',
            desired: 3840,
            ratio: 1,
            byWidth: true,
            want: (width: 2880, height: 2880),
          ),
          (
            name: 'a typed height sets the width',
            desired: 600,
            ratio: 4 / 3,
            byWidth: false,
            want: (width: 800, height: 600),
          ),
          (
            name: 'a typed height is limited by the pixel area',
            desired: 3840,
            ratio: 4 / 3,
            byWidth: false,
            want: (width: 3325, height: 2494),
          ),
          (
            name: 'a tall ratio keeps the height within the device maximum',
            desired: 3840,
            ratio: 0.5,
            byWidth: false,
            want: (width: 1920, height: 3840),
          ),
          (
            name: 'a typed height below the minimum is raised to it',
            desired: 100,
            ratio: 1,
            byWidth: false,
            want: (width: 240, height: 240),
          ),
        ];
    for (final c in cases) {
      expect(
        sizeAtAspectRatio(c.desired, c.ratio, byWidth: c.byWidth),
        c.want,
        reason: c.name,
      );
    }
  });
}
