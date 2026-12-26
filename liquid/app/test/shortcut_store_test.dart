import 'dart:async';
import 'dart:io';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/settings_file.dart';
import 'package:liquid/src/shortcuts/keymap.dart';
import 'package:liquid/src/shortcuts/shortcut_store.dart';

import 'fake_host.dart';

void main() {
  late Directory temp;
  late File file;
  late ShortcutStore store;
  final told = <String>[];

  final denied = PlatformException(code: 'approval', message: 'denied');

  setUp(() {
    temp = .systemTemp.createTempSync('shortcuts');
    file = File('${temp.path}/settings/shortcuts.json');
    told.clear();
    store = ShortcutStore(SettingsFile(file, told.add));
  });
  tearDown(() => temp.deleteSync(recursive: true));

  test('settings live in the platform app data folder', () {
    expect(
      settingsDirectory({'HOME': '/Users/b'}, .macOS),
      '/Users/b/Library/Application Support/Liquid',
    );
  });

  test('shortcuts of a newer version are told and kept', () async {
    await file.parent.create(recursive: true);
    await file.writeAsString('{"version":2}');
    expect(await store.load(), isNull);
    expect(told.single, startsWith('Could not read shortcuts.json: '));
    await store.save(.liquidKey());
    expect(await store.load(), isNotNull);
    expect(await File('${file.path}.unread').readAsString(), '{"version":2}');
  });

  test('a queued change leaves a failed Liquid key off', () async {
    final host = FakeHost()
      ..failure = denied
      ..gate = Completer();
    final shortcuts = await ShortcutController.load(store, host);

    final first = shortcuts.change(.liquidKey());
    final second = shortcuts.change(
      .liquidKey().change(.diff, const Keys(.keyE, liquid: true)),
    );
    host.gate!.complete();
    await Future.wait([first, second]);
    expect(shortcuts.value.liquidKey, isFalse);
    expect((await store.load())!.liquidKey, isFalse);
    expect(
      shortcuts.value.changed(.diff),
      isTrue,
      reason: 'the change itself stays',
    );
  });

  test('the Liquid key needs macOS 13 for its login item', () {
    expect(liquidKeySupported(.macOS, 'Version 27.0 (Build 26A428)'), isTrue);
    expect(
      liquidKeySupported(.macOS, 'Version 12.7.6 (Build 21H1320)'),
      isFalse,
    );
    expect(liquidKeySupported(.linux, '6.8.0'), isFalse);
  });
}
