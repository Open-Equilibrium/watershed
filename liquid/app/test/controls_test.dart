import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/shortcuts/shortcut_reveal.dart';
import 'package:liquid/src/theme/glass.dart';
import 'package:liquid/src/theme/icons.dart';
import 'package:liquid/src/theme/theme.dart';
import 'package:liquid/src/theme/tokens.g.dart';

import 'focus_kit.dart';

Future<void> press(WidgetTester tester, LogicalKeyboardKey key) async {
  await tester.sendKeyEvent(key);
  await tester.pumpAndSettle();
}

ShapeDecoration face(WidgetTester tester, Finder button) =>
    tester
            .widget<DecoratedBox>(
              find
                  .descendant(of: button, matching: find.byType(DecoratedBox))
                  .first,
            )
            .decoration
        as ShapeDecoration;

Color? textColor(WidgetTester tester, String label) =>
    tester.widget<Text>(find.text(label)).style?.color;

void main() {
  const light = WsPalette.light;

  testWidgets('a secondary button is bare at rest and round on hover', (
    tester,
  ) async {
    await pumpApp(
      tester,
      Scaffold(
        body: Center(
          child: SecondaryButton(label: 'Cancel', onPressed: () {}),
        ),
      ),
    );
    final button = find.byType(SecondaryButton);
    expect(face(tester, button).color, isNull);
    expect(face(tester, button).shape, isA<StadiumBorder>());
    expect((face(tester, button).shape as StadiumBorder).side, BorderSide.none);
    final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
    addTearDown(mouse.removePointer);
    await mouse.addPointer(location: tester.getCenter(button));
    await tester.pumpAndSettle();
    expect(face(tester, button).color, light.hoverCard);
  });

  testWidgets('a primary button is ink, round and semibold', (tester) async {
    await pumpApp(
      tester,
      Scaffold(
        body: Center(
          child: PrimaryButton(label: 'Merge', onPressed: () {}),
        ),
      ),
    );
    expect(face(tester, find.byType(PrimaryButton)).color, light.key);
    expect(textColor(tester, 'Merge'), light.onKey);
    expect(
      tester.widget<Text>(find.text('Merge')).style?.fontWeight,
      WsMetrics.fwSemibold,
    );
  });

  testWidgets('a focused button shows a 2 px ring with a 2 px card gap', (
    tester,
  ) async {
    final focus = FocusNode();
    addTearDown(focus.dispose);
    await pumpApp(
      tester,
      Scaffold(
        body: Center(
          child: SecondaryButton(
            label: 'Cancel',
            focusNode: focus,
            onPressed: () {},
          ),
        ),
      ),
    );
    final button = find.byType(SecondaryButton);
    expect(face(tester, button).shadows ?? const [], isEmpty);
    focus.requestFocus();
    await tester.pumpAndSettle();
    expect(face(tester, button).shadows, [
      BoxShadow(color: light.focus, spreadRadius: 2 * WsMetrics.focusWidth),
      BoxShadow(color: light.card, spreadRadius: WsMetrics.focusWidth),
    ]);
  });

  testWidgets('an icon button is a 28 px circle', (tester) async {
    await pumpApp(
      tester,
      Scaffold(
        body: Center(
          child: LiquidIconButton(
            icon: LucideIcons.x,
            tooltip: 'Close',
            onPressed: () {},
          ),
        ),
      ),
    );
    final button = find.byType(LiquidIconButton);
    expect(tester.getSize(button), const Size.square(28));
    expect(face(tester, button).shape, isA<CircleBorder>());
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
            FloatingPanel(rim: GlassRim.tide, child: Text('Tide')),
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
    'holding ⌘ shows ⏎ on the main action of a dialog, and releasing hides it',
    (tester) async {
      await tester.pumpWidget(
        ShortcutReveal(
          liquid: false,
          child: MaterialApp(
            theme: liquidTheme(Brightness.light),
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
      await tester.sendKeyDownEvent(LogicalKeyboardKey.metaLeft);
      await tester.pump(revealDelay);
      expectOne(find.text('⏎'));
      await tester.sendKeyUpEvent(LogicalKeyboardKey.metaLeft);
      await tester.pumpAndSettle();
      expectNone(find.text('⏎'));
    },
  );
}
