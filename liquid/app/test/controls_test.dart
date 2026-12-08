import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/shortcuts/shortcut_reveal.dart';
import 'package:liquid/src/theme/theme.dart';

import 'focus_kit.dart';

Future<void> press(WidgetTester tester, LogicalKeyboardKey key) async {
  await tester.sendKeyEvent(key);
  await tester.pumpAndSettle();
}

void main() {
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
      await tester.sendKeyDownEvent(LogicalKeyboardKey.metaLeft);
      await tester.pump(revealDelay);
      expectOne(find.text('⏎'));
      await tester.sendKeyUpEvent(LogicalKeyboardKey.metaLeft);
      await tester.pumpAndSettle();
      expectNone(find.text('⏎'));
    },
  );
}
