import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';

import 'css_kit.dart';

void main() {
  testWidgets('glass blurs what lies under it up to its own edge', (
    tester,
  ) async {
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.resetDevicePixelRatio);
    final kit = CssKit(tester);
    Map<String, Object?> bar(int left) => {
      'display': 'block',
      'position': 'absolute',
      'left': left,
      'top': 0,
      'width': 20,
      'height': 60,
      'background-color': '#ff0000ff',
    };
    await kit.show(
      el('html', 0, 0, [el('i', 1, 1), el('i', 2, 2), el('i', 3, 3)]),
      [
        {
          'display': 'block',
          'position': 'relative',
          'height': 60,
          'background-color': '#0000ffff',
        },
        bar(60)..['height'] = 35,
        bar(120),
        {
          'display': 'block',
          'position': 'absolute',
          'left': 20,
          'top': 10,
          'width': 120,
          'height': 40,
          'backdrop-filter': [
            ['blur', 4],
          ],
        },
      ],
    );
    expect((await kit.pixel(70, 60)).r, greaterThan(0.9));
    expect((await kit.pixel(70, 85)).b, greaterThan(0.9));
    final inside = await kit.pixel(120, 85);
    expect(inside.r, inExclusiveRange(0.4, 0.6));
    final near = await kit.pixel(137, 85);
    expect(near.r, greaterThan(0.9));
    final beyond = await kit.pixel(142, 85);
    expect((beyond.r, beyond.b), (0, 1));
  }, skip: !ui.ImageFilter.isShaderFilterSupported);
}
