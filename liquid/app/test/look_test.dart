import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/side_row.dart';
import 'package:liquid/src/theme/glass.dart';

import 'focus_kit.dart';
import 'steps_kit.dart' show showAlone;

void main() {
  testWidgets('glass turns opaque under Increase Contrast', (tester) async {
    Future<Color> surface({required bool highContrast}) async {
      await showAlone(
        tester,
        MediaQuery(
          data: MediaQueryData(highContrast: highContrast),
          child: const Center(
            child: Glass(child: SizedBox(width: 120, height: 40)),
          ),
        ),
      );
      return tester
          .widget<ColoredBox>(
            inside(find.byType(Glass), find.byType(ColoredBox)).first,
          )
          .color;
    }

    expect((await surface(highContrast: false)).a, lessThan(1));
    expect((await surface(highContrast: true)).a, 1);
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
      await showAlone(
        tester,
        const Center(child: Glass(child: SizedBox(width: 120, height: 40))),
      );
      Color surface() => tester
          .widget<ColoredBox>(
            inside(find.byType(Glass), find.byType(ColoredBox)).first,
          )
          .color;
      expect(surface().a, 1);
      await messenger.handlePlatformMessage(
        channel.name,
        const StandardMethodCodec().encodeMethodCall(
          MethodCall('reduceTransparency', false),
        ),
        (_) {},
      );
      await tester.pump();
      expect(surface().a, lessThan(1));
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
      await showAlone(
        tester,
        const Center(
          child: Column(
            mainAxisSize: .min,
            children: [
              Glass(child: SizedBox(width: 120, height: 40)),
              SoftStart(child: SizedBox(width: 120, height: 40)),
            ],
          ),
        ),
      );
      Color glassSurface() => tester
          .widget<ColoredBox>(
            inside(find.byType(Glass), find.byType(ColoredBox)).first,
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
      expect(glassSurface().a, 1);
      expect(softSolid(), isTrue);

      await messenger.handlePlatformMessage(
        channel.name,
        const StandardMethodCodec().encodeMethodCall(
          MethodCall('increaseContrast', false),
        ),
        (_) {},
      );
      await tester.pump();
      expect(glassSurface().a, lessThan(1));
      expect(softSolid(), isFalse);
    },
  );
}
