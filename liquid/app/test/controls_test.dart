import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/shortcuts/keymap.dart';
import 'package:liquid/src/shortcuts/shortcut_reveal.dart';
import 'package:liquid/src/theme/glass.dart';
import 'package:liquid/src/theme/theme.dart';

import 'focus_kit.dart';

void main() {
  testWidgets('segments wrap onto more lines at large text, never overflow', (
    tester,
  ) async {
    tester.platformDispatcher.textScaleFactorTestValue = 2;
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
    await pumpApp(
      tester,
      Scaffold(
        body: SizedBox(
          width: 200,
          child: Segments<String>(
            options: const [
              ('build', 'Read through Build box'),
              ('mac', 'Check This Mac again'),
            ],
            selected: 'build',
            onSelect: (_) {},
            wrap: true,
          ),
        ),
      ),
    );
    expect(tester.takeException(), isNull);
    expect(find.text('Check This Mac again'), findsOneWidget);
  });

  testWidgets('a floating panel is glass, neutral unless it is Tide\'s', (
    tester,
  ) async {
    await pumpApp(
      tester,
      const Scaffold(
        body: Column(
          children: [
            FloatingPanel(width: 120, child: Text('Menu')),
            FloatingPanel(rim: .tide, child: Text('Tide')),
          ],
        ),
      ),
    );
    GlassRim rimOf(String text) => tester
        .widget<Glass>(
          find.ancestor(of: find.text(text), matching: find.byType(Glass)),
        )
        .rim;
    expect(rimOf('Menu'), GlassRim.neutral);
    expect(rimOf('Tide'), GlassRim.tide);
    expect(tester.getSize(find.byType(Glass).first).width, 120);
  });

  testWidgets(
    'holding the reveal key shows Enter on the main action of a dialog, and '
    'releasing hides it',
    (tester) async {
      await tester.pumpWidget(
        ShortcutReveal(
          child: MaterialApp(
            theme: liquidTheme(.light),
            home: Builder(
              builder: (context) => TextButton(
                onPressed: () => showDialog<void>(
                  context: context,
                  builder: (dialog) => ActionDialog(
                    title: 'Merge?',
                    actions: [PrimaryButton(label: 'Merge', onPressed: () {})],
                    children: const [],
                  ),
                ),
                child: const Text('Open'),
              ),
            ),
          ),
        ),
      );
      await tap(tester, find.text('Open'));
      expect(
        find.ancestor(of: find.text('Merge?'), matching: find.byType(Glass)),
        findsOneWidget,
      );
      final (lead, enter) = controlLeads
          ? (LogicalKeyboardKey.controlLeft, 'Enter')
          : (LogicalKeyboardKey.metaLeft, '⏎');
      await tester.sendKeyDownEvent(lead);
      await tester.pump(revealDelay);
      expectOne(find.text(enter));
      await tester.sendKeyUpEvent(lead);
      await tester.pumpAndSettle();
      expectNone(find.text(enter));
    },
    variant: const TargetPlatformVariant({.macOS, .linux}),
  );
}
