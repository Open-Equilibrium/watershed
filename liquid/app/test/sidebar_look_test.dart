import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/side_row.dart';
import 'package:liquid/src/agent/sidebar.dart';

import 'core_kit.dart';
import 'focus_kit.dart';

void main() {
  final kit = CoreKit();

  Finder softStart(String text) => find.ancestor(
    of: find.descendant(of: find.byType(Sidebar), matching: find.text(text)),
    matching: find.byType(SoftStart),
  );

  bool solid(WidgetTester tester, String text) =>
      (tester
                  .widget<CustomPaint>(
                    find
                        .descendant(
                          of: softStart(text),
                          matching: find.byType(CustomPaint),
                        )
                        .first,
                  )
                  .painter!
              as SoftStartPainter)
          .solid;

  testWidgets('the workspace row names the current workspace', (tester) async {
    await kit.show(tester, const [TextPart('Hello')]);
    final row = find.byKey(const Key('current workspace'));
    expectOne(inside(row, find.text('Workspace')));
  });

  testWidgets('the open Page row turns solid under '
      'Increase Contrast', (tester) async {
    await kit.show(tester, const [TextPart('Hello')]);
    expect(softStart('Untitled'), findsOneWidget);
    expect(solid(tester, 'Untitled'), isFalse);

    tester.platformDispatcher.accessibilityFeaturesTestValue =
        const FakeAccessibilityFeatures(highContrast: true);
    addTearDown(tester.platformDispatcher.clearAccessibilityFeaturesTestValue);
    await tester.pumpAndSettle();
    expect(solid(tester, 'Untitled'), isTrue);
  });
}
