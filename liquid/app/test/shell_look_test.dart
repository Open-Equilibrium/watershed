import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/theme/tokens.g.dart';

import 'page_kit.dart';

void main() {
  final kit = PageKit();

  testWidgets('the window is chrome and the content sits on an inset card', (
    tester,
  ) async {
    await kit.show(tester, const [TextPart('Hello')]);
    final card = find.byKey(const Key('content card'));
    expect(tester.widget<Material>(card).color, WsPalette.light.card);
    final rect = tester.getRect(card);
    expect(rect.top, WsMetrics.rowHeader);
    expect(rect.right, 1400 - WsMetrics.space3);
    expect(rect.bottom, 900 - WsMetrics.space3);
    expect(
      tester.widget<Material>(find.byKey(const Key('window'))).color,
      WsPalette.light.chrome,
    );
  });
}
