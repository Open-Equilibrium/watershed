import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/shortcuts/keymap.dart';

void main() {
  test('no default key is kept for a fixed key', () {
    final kept = [for (final fixed in Fixed.values) fixed.label];
    for (final command in Command.values) {
      for (final bound in ShortcutSettings.standard().bindings(command)) {
        expect(
          reserved(command, bound),
          isNot(isIn(kept)),
          reason: '${command.name} ${bound.label}',
        );
      }
    }
  });

  test('a command the App menu runs keeps every fixed key, in any area', () {
    const commandF = Keys(.keyF, meta: true);
    const commandK = Keys(.keyK, meta: true);
    expect(reserved(.newSession, commandF), 'Find in the document');
    expect(reserved(.diff, commandK), 'Add or edit a link');
    expect(
      reserved(.commandCenter, commandF),
      isNull,
      reason: 'Command Center is no menu item',
    );
  });
}
