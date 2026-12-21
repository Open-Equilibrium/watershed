import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/side_row.dart';
import 'package:liquid/src/agent/sidebar.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/theme/icons.dart';

import 'fake_backend.dart';
import 'page_kit.dart';

void main() {
  final kit = PageKit();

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
    expect(
      find.descendant(of: row, matching: find.text('Workspace')),
      findsOneWidget,
    );
    expect(
      find.descendant(of: row, matching: find.byIcon(LucideIcons.chevronDown)),
      findsOneWidget,
    );
  });

  testWidgets('the open Page row runs into the card and turns solid under '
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

  Future<void> showThread(WidgetTester tester, {required bool tide}) async {
    final host = FakeAgentHost()
      ..threadList = [threadOf('thread-1', title: 'Fix login')];
    host.session.isBuiltIn = tide;
    final session = SessionState(host);
    await session.loadStart();
    await session.openThread('thread-1', root: acmeRoot);
    await kit.show(tester, const [], fresh: true, session: session);
    await tester.tap(find.bySemanticsLabel('Messages'));
    await tester.pumpAndSettle();
  }

  testWidgets('the open Tide thread runs into the card', (tester) async {
    await showThread(tester, tide: true);
    expect(softStart('Fix login'), findsOneWidget);
  });

  testWidgets('an open agent thread keeps its plain selection', (tester) async {
    await showThread(tester, tide: false);
    expect(softStart('Fix login'), findsNothing);
  });

  testWidgets(
    'an open row keeps its trailing text in the column of the others',
    (tester) async {
      await showThread(tester, tide: true);
      final row = find.byKey(const Key('session-thread-1'));
      final trailing = find
          .descendant(of: row, matching: find.byType(Opacity))
          .first;
      expect(
        tester.getTopRight(row).dx - tester.getTopRight(trailing).dx,
        sideInset,
      );
    },
  );
}
