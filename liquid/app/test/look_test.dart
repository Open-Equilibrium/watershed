import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/theme/glass.dart';
import 'package:liquid/src/theme/theme.dart';
import 'package:liquid/src/theme/tokens.g.dart';

import 'page_kit.dart';

void main() {
  final kit = PageKit();

  testWidgets('a Page title is set in Liquid Serif and its body text is not', (
    tester,
  ) async {
    await kit.show(tester, const [TextPart('Hello')]);
    final title = tester.widget<EditableText>(
      find.descendant(
        of: find.byKey(const Key('page-title')),
        matching: find.byType(EditableText),
      ),
    );
    expect(title.style.fontFamily, 'Liquid Serif');
    final body = tester.widget<RichText>(
      find.text('Hello', findRichText: true),
    );
    expect(body.text.style?.fontFamily, isNot('Liquid Serif'));
  });

  testWidgets('an H1 is set in Liquid Serif at 22 and an H2 in the UI font', (
    tester,
  ) async {
    await kit.show(tester, const [
      TextPart('Overview', BridgeTextStyle.heading1),
      TextPart('Details', BridgeTextStyle.heading2),
    ]);
    TextStyle? styleOf(String text) =>
        tester.widget<RichText>(find.text(text, findRichText: true)).text.style;
    final h1 = styleOf('Overview')!;
    expect(h1.fontFamily, 'Liquid Serif');
    expect(h1.fontSize, closeTo(22 * WsMetrics.headingAdjust, 0.01));
    expect(styleOf('Details')?.fontFamily, isNot('Liquid Serif'));
  });

  testWidgets('glass turns opaque under Increase Contrast', (tester) async {
    Future<Color> surface({required bool highContrast}) async {
      await tester.pumpWidget(
        MaterialApp(
          theme: liquidTheme(Brightness.light),
          home: MediaQuery(
            data: MediaQueryData(highContrast: highContrast),
            child: const Center(
              child: Glass(child: SizedBox(width: 120, height: 40)),
            ),
          ),
        ),
      );
      return tester
          .widget<ColoredBox>(
            find
                .descendant(
                  of: find.byType(Glass),
                  matching: find.byType(ColoredBox),
                )
                .first,
          )
          .color;
    }

    expect(await surface(highContrast: false), WsPalette.light.glass);
    expect(await surface(highContrast: true), WsPalette.light.glassOpaque);
  });

  testWidgets(
    'glass turns opaque under Reduce Transparency, read at start and on change',
    (tester) async {
      const channel = MethodChannel('liquid/accessibility');
      final messenger = tester.binding.defaultBinaryMessenger;
      messenger.setMockMethodCallHandler(channel, (call) async => true);
      addTearDown(() {
        messenger.setMockMethodCallHandler(channel, null);
        reduceTransparency.value = false;
      });
      await watchReduceTransparency();
      await tester.pumpWidget(
        MaterialApp(
          theme: liquidTheme(Brightness.light),
          home: const Center(
            child: Glass(child: SizedBox(width: 120, height: 40)),
          ),
        ),
      );
      Color surface() => tester
          .widget<ColoredBox>(
            find
                .descendant(
                  of: find.byType(Glass),
                  matching: find.byType(ColoredBox),
                )
                .first,
          )
          .color;
      expect(surface(), WsPalette.light.glassOpaque);
      await messenger.handlePlatformMessage(
        channel.name,
        const StandardMethodCodec().encodeMethodCall(
          MethodCall('reduceTransparency', false),
        ),
        (_) {},
      );
      await tester.pump();
      expect(surface(), WsPalette.light.glass);
    },
  );
}
