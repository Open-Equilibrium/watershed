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

  testWidgets('a quick second click answers nothing, a slow one does, and keys '
      'and screen readers are not delayed', (tester) async {
    final semantics = tester.ensureSemantics();
    final focus = FocusNode();
    addTearDown(focus.dispose);
    var answers = 0;
    await pumpApp(
      tester,
      Scaffold(
        body: FocusableButtons(
          child: PrimaryButton(
            label: 'Add',
            focusNode: focus,
            onPressed: () => answers++,
          ),
        ),
      ),
    );
    final add = find.text('Add');
    await press(tester, add);
    await tester.pump(const Duration(milliseconds: 200));
    await tester.tap(add);
    expect(answers, 1);
    focus.requestFocus();
    await tester.pump();
    await tester.sendKeyEvent(.enter);
    expect(answers, 2);
    tester.semantics.tap(find.semantics.byLabel('Add'));
    expect(answers, 3);
    await tester.pump(answerStands);
    await tester.tap(add);
    expect(answers, 4);

    final at = tester.getRect(add);
    for (final (place, close, again) in [
      (
        Rect.fromPoints(at.topLeft - const Offset(200, 200), at.center),
        at.topLeft,
        at.center,
      ),
      (at, at.center, at.center),
    ]) {
      late final OverlayEntry cover;
      cover = OverlayEntry(
        builder: (_) => Positioned.fromRect(
          rect: place,
          child: GestureDetector(
            onTap: () => cover.remove(),
            child: const ColoredBox(color: Color(0xFF000000)),
          ),
        ),
      );
      tester.state<OverlayState>(find.byType(Overlay).first).insert(cover);
      await tester.pump(answerStands);
      await tester.tapAt(close);
      await tester.pump(const Duration(milliseconds: 200));
      await tester.tapAt(again);
      expect(answers, 4, reason: 'the click closed what covered the button');
      await tester.pump();
      expect(cover.mounted, isFalse);
    }
    await tester.pump(answerStands);
    await tester.tap(add);
    expect(answers, 5);
    semantics.dispose();
  });
}
