import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/shortcuts/keymap.dart';

import 'focus_kit.dart';

void main() {
  testWidgets(
    'arrows skip disabled rows and wrap, Home and End jump, ⏎ takes the highlighted row, esc is left to the menu owner',
    (tester) async {
      final taken = <String>[];
      var closed = false;
      await pumpApp(
        tester,
        Scaffold(
          body: Center(
            child: CallbackShortcuts(
              bindings: {
                const Keys(LogicalKeyboardKey.escape).activator: () =>
                    closed = true,
              },
              child: Menu(
                width: 200,
                entries: [
                  const MenuHeading('Group'),
                  MenuRow(label: 'One', onTap: () => taken.add('One')),
                  const MenuRow(label: 'Off'),
                  MenuRow(label: 'Two', onTap: () => taken.add('Two')),
                  const MenuDivider(),
                  MenuRow(
                    label: 'Three',
                    danger: true,
                    onTap: () => taken.add('Three'),
                  ),
                ],
              ),
            ),
          ),
        ),
      );

      Future<void> press(LogicalKeyboardKey key) async {
        await tester.sendKeyEvent(key);
        await tester.pumpAndSettle();
      }

      await press(LogicalKeyboardKey.arrowDown);
      await press(LogicalKeyboardKey.arrowDown);
      await press(LogicalKeyboardKey.enter);
      expect(taken, ['Two']);

      await press(LogicalKeyboardKey.end);
      await press(LogicalKeyboardKey.enter);
      expect(taken, ['Two', 'Three']);

      await press(LogicalKeyboardKey.home);
      await press(LogicalKeyboardKey.arrowUp);
      await press(LogicalKeyboardKey.enter);
      expect(taken, ['Two', 'Three', 'Three']);

      await press(LogicalKeyboardKey.escape);
      expect(closed, isTrue);
    },
  );
}
