import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/shell.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/settings/shortcuts_page.dart';
import 'package:liquid/src/shortcuts/keymap.dart';
import 'package:liquid/src/shortcuts/shortcut_store.dart';

import 'fake_backend.dart';
import 'focus_kit.dart';

const metaE = Keys(.keyE, meta: true);
const metaN = Keys(.keyN, meta: true);
const replaceAsk = 'Replace the Custom profile?';
const clearNew = 'Use anyway, clear New thread';

void main() {
  late ShortcutController shortcuts;

  Future<void> show(WidgetTester tester, ShortcutSettings stored) async {
    await tester.binding.setSurfaceSize(const Size(1600, 1000));
    shortcuts = ShortcutController(stored);
    final state = SessionState(FakeAgentHost());
    await tester.pump();
    await state.openThread('thread-1', root: acmeRoot);
    await pumpApp(tester, AgentShell(state: state, shortcuts: shortcuts));
  }

  Future<void> press(
    WidgetTester tester,
    LogicalKeyboardKey key, {
    LogicalKeyboardKey? holding,
  }) async {
    if (holding != null) {
      await tester.sendKeyDownEvent(holding, platform: 'macos');
    }
    await tester.sendKeyEvent(key, platform: 'macos');
    if (holding != null) {
      await tester.sendKeyUpEvent(holding, platform: 'macos');
    }
    await tester.pumpAndSettle();
  }

  Future<void> pressMeta(WidgetTester tester, LogicalKeyboardKey key) =>
      press(tester, key, holding: .metaLeft);

  Future<void> tapText(WidgetTester tester, String text) async {
    await tester.ensureVisible(find.text(text));
    await tester.tap(find.text(text));
    await tester.pumpAndSettle();
  }

  Future<void> openSettings(WidgetTester tester) => pressMeta(tester, .comma);

  Future<void> record(
    WidgetTester tester,
    String label,
    LogicalKeyboardKey key,
  ) async {
    await tapText(tester, label);
    await pressMeta(tester, key);
  }

  Future<void> recordDiff(WidgetTester tester, LogicalKeyboardKey key) async {
    await openSettings(tester);
    final diff = find.text('⌘D').first;
    await tester.ensureVisible(diff);
    await tester.tap(diff);
    await tester.pumpAndSettle();
    await pressMeta(tester, key);
  }

  testWidgets('keys another action in the area ask first', (tester) async {
    await show(tester, .standard());
    await openSettings(tester);

    await record(tester, '⌘L', .keyN);
    expectOne(find.textContaining('already runs'));
    expect(shortcuts.value.changed(.focusInput), isFalse);

    await tapText(tester, clearNew);
    expect(shortcuts.value.bindings(.focusInput), [metaN]);
    expect(shortcuts.value.bindings(.newSession), isEmpty);

    await tapText(tester, 'Reset all to defaults');
    expect(shortcuts.value, ShortcutSettings.standard());
  });

  testWidgets(
    'resetting a command whose keys another command took asks first',
    (tester) async {
      await show(tester, .standard());
      await recordDiff(tester, .keyN);
      await tapText(tester, clearNew);

      await tapText(tester, 'Reset to ⌘N');
      expectOne(find.textContaining('already runs Diff'));
      expect(
        shortcuts.value.bindings(.newSession),
        isEmpty,
        reason: 'nothing changes before the user agrees',
      );

      await tapText(tester, 'Use anyway, clear Diff');
      expect(shortcuts.value.bindings(.newSession), [metaN]);
      expect(shortcuts.value.bindings(.diff), isEmpty);
    },
  );

  testWidgets('the Page group lists the Block shortcuts', (tester) async {
    await show(tester, .standard());
    await openSettings(tester);

    expectOne(find.text('Move the selected Block up'));
    expectOne(find.text('Move the selected Block down'));
    expectOne(find.text('Delete the selected Block'));
    final search = find.descendant(
      of: find.byType(ShortcutsPane),
      matching: find.byType(TextField),
    );
    await tester.enterText(search, '  DELETE THE SELECTED  ');
    await tester.pumpAndSettle();
    expectOne(find.text('Delete the selected Block'));
    expectNone(find.text('Move the selected Block up'));
    await tester.enterText(search, '⌘n');
    await tester.pumpAndSettle();
    expectOne(find.text('New thread'));
    expectNone(find.text('Delete the selected Block'));
  });

  group('a change that would replace a kept Custom profile', () {
    final kept = ShortcutSettings.standard().change(Command.usage, metaN);

    for (final byKeyboard in [false, true]) {
      testWidgets(
        'replaces it ${byKeyboard ? 'with Tab and ⏎' : 'on a click'}',
        (tester) async {
          await show(tester, kept.choose(Profile.standard));
          await recordDiff(tester, .keyE);
          expectOne(find.text(replaceAsk));
          if (byKeyboard) {
            await press(tester, .tab);
            await press(tester, .enter);
          } else {
            await tapText(tester, 'Replace Custom');
          }
          expect(shortcuts.value.profile, Profile.custom);
          expect(shortcuts.value.bindings(.diff), [metaE]);
          expect(shortcuts.value.changes.length, 1);
        },
      );
    }
  });
}
