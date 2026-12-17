import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/shortcuts/keymap.dart';

void main() {
  test('no default key is kept for a fixed key or Caps Lock', () {
    final kept = [for (final fixed in Fixed.values) fixed.label, 'capitals'];
    for (final keys in [
      ShortcutSettings.standard(),
      ShortcutSettings.liquidKey(),
    ]) {
      for (final command in Command.values) {
        for (final bound in keys.bindings(command)) {
          expect(
            reserved(command, bound),
            isNot(isIn(kept)),
            reason: '${keys.base.label} ${command.name} ${bound.label}',
          );
        }
      }
    }
  });

  test('a command the App menu runs keeps every fixed key, in any area', () {
    const commandF = Keys(LogicalKeyboardKey.keyF, meta: true);
    const commandK = Keys(LogicalKeyboardKey.keyK, meta: true);
    expect(reserved(Command.newSession, commandF), 'Find in the document');
    expect(reserved(Command.diff, commandK), 'Add or edit a link');
    expect(
      reserved(Command.commandCenter, commandF),
      isNull,
      reason: 'Command Center is no menu item',
    );
  });
}
