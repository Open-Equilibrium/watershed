import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/shell.dart';
import 'package:liquid/src/rust/api/events.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/settings/shortcuts_page.dart';
import 'package:liquid/src/shortcuts/keymap.dart';
import 'package:liquid/src/shortcuts/shortcut_store.dart';

import 'fake_backend.dart';
import 'focus_kit.dart';
import 'fake_host.dart';

const metaD = Keys(LogicalKeyboardKey.keyD, meta: true);
const metaE = Keys(LogicalKeyboardKey.keyE, meta: true);
const metaN = Keys(LogicalKeyboardKey.keyN, meta: true);
const replaceAsk = 'Replace the Custom profile?';
const clearNew = 'Use anyway, clear New thread';

void main() {
  late FakeHost host;
  late MemoryStore store;
  late ShortcutController shortcuts;
  late FakeAgentHost project;

  Future<void> show(WidgetTester tester, ShortcutSettings? stored) async {
    await tester.binding.setSurfaceSize(const Size(1600, 1000));
    project = FakeAgentHost();
    host = FakeHost();
    store = MemoryStore(stored);
    shortcuts = await ShortcutController.load(store, host);
    final state = SessionState(project);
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
      press(tester, key, holding: LogicalKeyboardKey.metaLeft);

  Future<void> tapText(WidgetTester tester, String text) async {
    await tester.ensureVisible(find.text(text));
    await tester.tap(find.text(text));
    await tester.pumpAndSettle();
  }

  Future<void> openSettings(WidgetTester tester) =>
      pressMeta(tester, LogicalKeyboardKey.comma);

  Future<void> record(
    WidgetTester tester,
    String label,
    LogicalKeyboardKey key,
  ) async {
    await tapText(tester, label);
    await pressMeta(tester, key);
  }

  Future<void> recordDiff(WidgetTester tester) async {
    await openSettings(tester);
    final diff = find.text('⌘D').first;
    await tester.ensureVisible(diff);
    await tester.tap(diff);
    await tester.pumpAndSettle();
    await pressMeta(tester, LogicalKeyboardKey.keyE);
  }

  testWidgets('keys another action in the area ask first', (tester) async {
    await show(tester, ShortcutSettings.standard());
    await openSettings(tester);

    await record(tester, '⌘L', LogicalKeyboardKey.keyN);
    expectOne(find.textContaining('already runs'));
    expect(shortcuts.value.changed(Command.focusInput), isFalse);

    await tapText(tester, clearNew);
    expect(shortcuts.value.bindings(Command.focusInput), [metaN]);
    expect(shortcuts.value.bindings(Command.newSession), isEmpty);

    await tapText(tester, 'Reset all to defaults');
    expect(shortcuts.value, ShortcutSettings.standard());
  });

  testWidgets(
    'resetting a command whose keys another command took asks first',
    (tester) async {
      await show(tester, ShortcutSettings.liquidKey());
      await openSettings(tester);
      await tapText(tester, '⇪D');
      await press(tester, LogicalKeyboardKey.keyN, holding: liquidKey);
      await tapText(tester, clearNew);

      await tapText(tester, 'Reset to ⇪N');
      expectOne(find.textContaining('already runs Diff'));
      expect(shortcuts.value.bindings(Command.newSession), [
        metaN,
      ], reason: 'nothing changes before the user agrees');

      await tapText(tester, 'Use anyway, clear Diff');
      expect(shortcuts.value.bindings(Command.newSession), [
        const Keys(LogicalKeyboardKey.keyN, liquid: true),
        metaN,
      ]);
      expect(shortcuts.value.bindings(Command.diff), [metaD]);
    },
  );

  testWidgets('choosing a profile applies it at once', (tester) async {
    await show(tester, ShortcutSettings.liquidKey());
    await openSettings(tester);
    expect(host.calls, [true], reason: 'a stored Liquid key is turned on');

    await tapText(tester, 'Standard');
    expect(store.saved, ShortcutSettings.standard());
    expect(host.calls, [true, false]);
    expectNone(find.text('tap ⇪'));

    await tapText(tester, 'Custom');
    await tester.tap(find.byType(Switch));
    await tester.pumpAndSettle();
    expect(shortcuts.value.liquidKey, isTrue);
    expect(host.calls, [true, false, true]);
  });

  testWidgets('the Page group lists the Block shortcuts', (tester) async {
    await show(tester, ShortcutSettings.standard());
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

  testWidgets(
    'the first-start profile choice survives an intervening question',
    (tester) async {
      await show(tester, null);
      const asks = 'How do you want to use the keyboard?';
      expectOne(find.text(asks));
      project.session.emit(
        event(
          BridgeEventKind.requestOpened,
          901,
          request: questionsOf('q1', [questionOf('q1', 'Sure?')]),
        ),
      );
      await tester.pumpAndSettle();
      expect(
        find.text(asks),
        findsOneWidget,
        reason: 'a question does not pop it',
      );
      expect(store.saved, isNull, reason: 'nobody chose a profile');

      project.session.emit(
        event(BridgeEventKind.requestResolved, 900, requestId: 'q1'),
      );
      await tester.pumpAndSettle();
      expectOne(find.text(asks));
      await tapText(tester, 'Use Liquid key');
      expectNone(find.text(asks));
      expect(store.saved, ShortcutSettings.liquidKey());
      expect(host.calls, [true]);
    },
  );

  group('a change that would replace a kept Custom profile', () {
    final kept = ShortcutSettings.liquidKey().change(
      Command.diff,
      const Keys(LogicalKeyboardKey.keyE, liquid: true),
    );

    for (final byKeyboard in [false, true]) {
      testWidgets(
        'replaces it ${byKeyboard ? 'with Tab and ⏎' : 'on a click'}',
        (tester) async {
          await show(tester, kept.choose(Profile.standard));
          await recordDiff(tester);
          expectOne(find.text(replaceAsk));
          if (byKeyboard) {
            await press(tester, LogicalKeyboardKey.tab);
            await press(tester, LogicalKeyboardKey.enter);
          } else {
            await tapText(tester, 'Replace Custom');
          }
          expect(shortcuts.value.profile, Profile.custom);
          expect(shortcuts.value.base, Profile.standard);
          expect(shortcuts.value.bindings(Command.diff), [metaE]);
          expect(shortcuts.value.changes.length, 1);
        },
      );
    }
  });
}
