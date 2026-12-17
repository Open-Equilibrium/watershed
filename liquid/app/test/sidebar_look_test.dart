import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/theme/tokens.g.dart';

import 'page_kit.dart';

void main() {
  final kit = PageKit();

  testWidgets('a heading names its section and adds with a round + beside '
      'it', (tester) async {
    await kit.show(tester, const [TextPart('Hello')]);
    final style = tester.widget<Text>(find.text('Tables')).style!;
    expect(style.fontWeight, WsMetrics.fwSemibold);
    expect(style.color, WsPalette.light.textMuted);
    expect(tester.getSize(find.byTooltip('New Table')), const Size(24, 24));
    expect(
      tester.getSize(find.byTooltip('New Page or Source').first),
      const Size(24, 24),
    );
  });
}
