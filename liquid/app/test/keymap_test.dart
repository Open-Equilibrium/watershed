import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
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

  test('Control leads on Linux and leaves the usual text keys alone', () {
    final standard = ShortcutSettings.standard();
    Map<Command, List<Command>> shared() => {
      for (final command in Command.values)
        if (command.keys case final keys?)
          command: standard.conflicts(command, keys),
    };
    final before = shared();
    debugDefaultTargetPlatformOverride = .linux;
    addTearDown(() => debugDefaultTargetPlatformOverride = null);
    expect(shared(), before);
    expect(standard.label(.settings), 'Ctrl+,');
    expect(standard.label(.toggleSidebar), 'Ctrl+Alt+S');
    expect(standard.label(.nextTab), 'Ctrl+Page Down');
    expect(standard.label(.newTerminal), 'Ctrl+Shift+N');
    expect(standard.label(.splitTerminalVertically), 'Ctrl+Alt+Shift+D');
    expect(Fixed.findInTerminal.display, 'Ctrl+Shift+F');
    expect(Fixed.nextOrPreviousTab.display, 'Ctrl+Tab Ctrl+Shift+Tab');
    expect(shownKeys('⌘-click'), 'Ctrl-click');
    expect(shownKeys('⌘ Enter'), 'Ctrl+Enter');

    const letters = [
      LogicalKeyboardKey.keyA,
      LogicalKeyboardKey.keyC,
      LogicalKeyboardKey.keyV,
      LogicalKeyboardKey.keyX,
      LogicalKeyboardKey.keyY,
      LogicalKeyboardKey.keyZ,
    ];
    const moves = [
      LogicalKeyboardKey.arrowLeft,
      LogicalKeyboardKey.arrowRight,
      LogicalKeyboardKey.home,
      LogicalKeyboardKey.end,
      LogicalKeyboardKey.backspace,
      LogicalKeyboardKey.delete,
    ];
    final textKeys = {
      for (final key in [...letters, ...moves]) Keys(key, control: true),
      for (final key in <LogicalKeyboardKey>[.keyV, .keyZ, ...moves])
        Keys(key, control: true, shift: true),
    };
    for (final command in Command.values) {
      final keys = command.keys;
      if (keys == null) continue;
      expect(keys.meta, isFalse, reason: command.name);
      if (const {Area.app, Area.input, Area.question}.contains(command.area)) {
        expect(textKeys, isNot(contains(keys)), reason: command.name);
      }
    }
  });
}
