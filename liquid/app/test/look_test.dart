import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/side_row.dart';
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
      messenger.setMockMethodCallHandler(
        channel,
        (call) async => call.method == 'reduceTransparency',
      );
      addTearDown(() {
        messenger.setMockMethodCallHandler(channel, null);
        reduceTransparency.value = false;
        increaseContrast.value = false;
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

  testWidgets('glass blurs share the backdrop group of the app', (
    tester,
  ) async {
    await tester.pumpWidget(
      BackdropGroup(
        child: MaterialApp(
          theme: liquidTheme(Brightness.light),
          home: const Center(
            child: Glass(child: SizedBox(width: 120, height: 40)),
          ),
        ),
      ),
    );
    final glass = find.byType(Glass);
    final blur = tester.renderObject<RenderBackdropFilter>(
      find.descendant(of: glass, matching: find.byType(BackdropFilter)),
    );
    expect(blur.backdropKey, isNotNull);
    expect(
      blur.backdropKey,
      BackdropGroup.of(tester.element(glass))!.backdropKey,
    );
  });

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
      await watchReduceTransparency();
      await tester.pumpWidget(
        MaterialApp(
          theme: liquidTheme(Brightness.light),
          home: const Center(
            child: Column(
              mainAxisSize: MainAxisSize.min,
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

  testWidgets('a tooltip is a 28 px glass tip with 12/16 text', (tester) async {
    final tip = GlobalKey<TooltipState>();
    await tester.pumpWidget(
      MaterialApp(
        theme: liquidTheme(Brightness.light),
        home: Center(
          child: Tooltip(
            key: tip,
            message: 'Settings',
            child: const SizedBox.square(dimension: 28),
          ),
        ),
      ),
    );
    tip.currentState!.ensureTooltipVisible();
    await tester.pumpAndSettle();
    final label = find.text('Settings');
    final box = find.ancestor(of: label, matching: find.byType(Container));
    final face =
        tester.widget<Container>(box.first).decoration! as BoxDecoration;
    expect(face.color, WsPalette.light.glassOpaque);
    expect(face.border, Border.all(color: WsPalette.light.glassRim));
    expect(tester.getSize(box.first).height, WsMetrics.sizeButton);
    final style = tester.widget<Text>(label).style!;
    expect(style.fontSize, WsMetrics.fsSmall);
    expect(style.height! * style.fontSize!, WsMetrics.lhSmallDense);
    expect(style.color, WsPalette.light.text);
  });

  testWidgets('History, Page history and Settings float on glass', (
    tester,
  ) async {
    Finder glassIn(String key) =>
        find.descendant(of: find.byKey(Key(key)), matching: find.byType(Glass));
    await kit.show(tester, const [TextPart('Hello')]);
    kit.workspace.history.value = (block: null, name: '');
    await tester.pumpAndSettle();
    expect(glassIn('history'), findsOneWidget);
    kit.workspace.history.value = null;
    await tester.pumpAndSettle();
    await tester.tap(find.byTooltip('Page history'));
    await tester.pumpAndSettle();
    expect(glassIn('page history'), findsOneWidget);
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    await tester.tap(find.byTooltip('Settings'));
    await tester.pumpAndSettle();
    expect(glassIn('settings'), findsOneWidget);
  });
}
