import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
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
}
