import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/settings/shortcut_groups.dart';
import 'package:liquid/src/shortcuts/keymap.dart';

void main() {
  testWidgets(
    'a key that types with AltGr on Windows is never a shortcut',
    variant: TargetPlatformVariant.only(.windows),
    (tester) async {
      await tester.sendKeyDownEvent(.controlLeft);
      await tester.sendKeyDownEvent(.altRight);
      final braces = Fixed.switchWorkspace.keys[6].activator;
      bool runs(String? typed) => braces.accepts(
        KeyDownEvent(
          logicalKey: .digit7,
          physicalKey: .digit7,
          character: typed,
          timeStamp: .zero,
        ),
        .instance,
      );
      expect(runs(null), isTrue);
      expect(runs('{'), isFalse);
      await tester.sendKeyUpEvent(.altRight);
      await tester.sendKeyUpEvent(.controlLeft);
    },
  );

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

  test('Linux adds its usual keys beside the others and lists them', () {
    final standard = ShortcutSettings.standard();
    List<String> labels(Command command) => [
      for (final keys in standard.bindings(command)) keys.label,
    ];
    expect(labels(.goBack), ['⌘[']);
    expect(systemGroups.single.$2.map((entry) => entry.fixedKeys), [
      '⌘Z',
      '⇧⌘Z',
    ]);
    debugDefaultTargetPlatformOverride = .linux;
    addTearDown(() => debugDefaultTargetPlatformOverride = null);
    expect(reserved(.queue, const Keys(.enter, control: true)), isNull);
    expect(
      reserved(.toggleToDo, const Keys(.f10, shift: true)),
      Fixed.spellingMenu.label,
    );
    expect(labels(.goBack), ['Ctrl+[', 'Alt+←']);
    expect(labels(.goForward), ['Ctrl+]', 'Alt+→']);
    expect(
      [
        for (final entry in systemGroups.single.$2)
          (entry.label, entry.fixedKeys),
      ],
      [
        ('Undo', 'Ctrl+Z'),
        ('Redo', 'Ctrl+Shift+Z / Ctrl+Y'),
        ('Full screen', 'F11'),
        ('Quit', 'Ctrl+Q'),
      ],
    );
    for (final (keys, use) in const [
      (Keys(.keyQ, control: true), 'Quit'),
      (Keys(.f11), 'Full Screen'),
      (Keys(.keyY, control: true), 'Redo'),
    ]) {
      expect(reserved(.diff, keys), use);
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
    expect(Fixed.nextOrPreviousTab.display, 'Ctrl+Tab / Ctrl+Shift+Tab');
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
