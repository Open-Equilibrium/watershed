import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/side_row.dart';
import 'package:liquid/src/theme/font_probe.dart';
import 'package:liquid/src/theme/glass.dart';
import 'package:liquid/src/theme/look.dart';
import 'package:liquid/src/theme/theme.dart';
import 'package:liquid/src/theme/tokens.g.dart';

import 'core_kit.dart';

void main() {
  final kit = CoreKit();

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

  testWidgets('a chosen font that is no longer installed is kept and not '
      'drawn', (tester) async {
    const gone = 'Nanum Pen Script';
    const look = Look(
      interfaceFont: gone,
      separateFonts: true,
      picks: {
        .prompt: (family: gone, size: 14),
        .code: (family: 'Monaco', size: 13),
        .terminal: (family: gone, size: 12),
      },
    );
    final theme = liquidTheme(.light, look);
    final drawn = theme.extension<WsTheme>()!.look;
    expect(theme.textTheme.bodyMedium!.fontFamily, isNot(gone));
    expect(drawn.interfaceFont, isEmpty);
    expect(drawn.used(.prompt), (family: '', size: 14));
    expect(drawn.codeFonts.first, 'Monaco');
    expect(drawn.terminalFonts, isNot(contains(gone)));
    expect(look.picked(.terminal).family, gone);
    expect(FontProbe.installed(gone), isFalse);
  }, skip: !Platform.isMacOS);

  testWidgets('glass turns opaque under Increase Contrast', (tester) async {
    Future<Color> surface({required bool highContrast}) async {
      await tester.pumpWidget(
        MaterialApp(
          theme: liquidTheme(.light),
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
      messenger.setMockMethodCallHandler(
        channel,
        (call) async => call.method == 'reduceTransparency',
      );
      addTearDown(() {
        messenger.setMockMethodCallHandler(channel, null);
        reduceTransparency.value = false;
        increaseContrast.value = false;
      });
      await watchAccessibility();
      await tester.pumpWidget(
        MaterialApp(
          theme: liquidTheme(.light),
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

  testWidgets(
    'glass and soft selections turn solid under Increase Contrast from macOS, '
    'read at start and on change',
    (tester) async {
      const channel = MethodChannel('liquid/accessibility');
      final messenger = tester.binding.defaultBinaryMessenger;
      messenger.setMockMethodCallHandler(
        channel,
        (call) async => call.method == 'increaseContrast',
      );
      addTearDown(() {
        messenger.setMockMethodCallHandler(channel, null);
        reduceTransparency.value = false;
        increaseContrast.value = false;
      });
      await watchAccessibility();
      await tester.pumpWidget(
        MaterialApp(
          theme: liquidTheme(.light),
          home: const Center(
            child: Column(
              mainAxisSize: .min,
              children: [
                Glass(child: SizedBox(width: 120, height: 40)),
                SoftStart(child: SizedBox(width: 120, height: 40)),
              ],
            ),
          ),
        ),
      );
      Color glassSurface() => tester
          .widget<ColoredBox>(
            find
                .descendant(
                  of: find.byType(Glass),
                  matching: find.byType(ColoredBox),
                )
                .first,
          )
          .color;
      bool softSolid() =>
          (tester
                      .widget<CustomPaint>(
                        find
                            .descendant(
                              of: find.byType(SoftStart),
                              matching: find.byType(CustomPaint),
                            )
                            .first,
                      )
                      .painter!
                  as SoftStartPainter)
              .solid;
      expect(glassSurface(), WsPalette.light.glassOpaque);
      expect(softSolid(), isTrue);

      await messenger.handlePlatformMessage(
        channel.name,
        const StandardMethodCodec().encodeMethodCall(
          MethodCall('increaseContrast', false),
        ),
        (_) {},
      );
      await tester.pump();
      expect(glassSurface(), WsPalette.light.glass);
      expect(softSolid(), isFalse);
    },
  );

  testWidgets('History, Page history and Settings float on glass', (
    tester,
  ) async {
    Finder glassIn(String key) =>
        find.descendant(of: find.byKey(Key(key)), matching: find.byType(Glass));
    await kit.show(tester, const [TextPart('Hello')]);
    kit.workspace.history.value = (block: null, name: '', page: null);
    await tester.pumpAndSettle();
    expect(glassIn('history'), findsOneWidget);
    kit.workspace.history.value = null;
    await tester.pumpAndSettle();
    await tester.tap(find.byTooltip('Page history'));
    await tester.pumpAndSettle();
    expect(glassIn('page history'), findsOneWidget);
    await tester.sendKeyEvent(.escape);
    await tester.pumpAndSettle();
    await tester.tap(find.byTooltip('Settings'));
    await tester.pumpAndSettle();
    expect(glassIn('settings'), findsOneWidget);
  });
}
