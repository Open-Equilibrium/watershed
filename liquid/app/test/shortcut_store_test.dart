import 'dart:async';
import 'dart:io';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/shortcuts/keymap.dart';
import 'package:liquid/src/shortcuts/shortcut_store.dart';

import 'fake_host.dart';

void main() {
  late Directory temp;
  late File file;
  late ShortcutStore store;

  final denied = PlatformException(code: 'approval', message: 'denied');

  setUp(() {
    temp = Directory.systemTemp.createTempSync('shortcuts');
    file = File('${temp.path}/settings/shortcuts.json');
    store = ShortcutStore(file);
  });
  tearDown(() => temp.deleteSync(recursive: true));

  test('settings live in the platform app data folder', () {
    expect(
      settingsDirectory({'HOME': '/Users/b'}, TargetPlatform.macOS),
      '/Users/b/Library/Application Support/Liquid',
    );
  });

  test('a queued change leaves a failed Liquid key off', () async {
    final host = FakeHost()
      ..failure = denied
      ..gate = Completer();
    final shortcuts = await ShortcutController.load(store, host);

    final first = shortcuts.change(ShortcutSettings.liquidKey());
    final second = shortcuts.change(
      ShortcutSettings.liquidKey().change(
        Command.diff,
        const Keys(LogicalKeyboardKey.keyE, liquid: true),
      ),
    );
    host.gate!.complete();
    await Future.wait([first, second]);
    expect(shortcuts.value.liquidKey, isFalse);
    expect((await store.load())!.liquidKey, isFalse);
    expect(
      shortcuts.value.changed(Command.diff),
      isTrue,
      reason: 'the change itself stays',
    );
  });

  test('the Liquid key needs macOS 13 for its login item', () {
    expect(
      liquidKeySupported(TargetPlatform.macOS, 'Version 27.0 (Build 26A428)'),
      isTrue,
    );
    expect(
      liquidKeySupported(
        TargetPlatform.macOS,
        'Version 12.7.6 (Build 21H1320)',
      ),
      isFalse,
    );
    expect(liquidKeySupported(TargetPlatform.linux, '6.8.0'), isFalse);
  });
}
