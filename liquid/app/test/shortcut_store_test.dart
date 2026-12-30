import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/settings_file.dart';
import 'package:liquid/src/shortcuts/keymap.dart';
import 'package:liquid/src/shortcuts/shortcut_store.dart';

void main() {
  late Directory temp;
  late File file;
  late ShortcutStore store;
  final told = <String>[];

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
    const home = {'HOME': '/home/b'};
    expect(settingsDirectory(home, .linux), '/home/b/.config/liquid');
    expect(dataDirectory(home, .linux), '/home/b/.local/share/liquid');
    expect(
      dataDirectory({...home, 'XDG_DATA_HOME': '/data'}, .linux),
      '/data/liquid',
    );
    expect(
      dataDirectory({'HOME': '/Users/b'}, .macOS),
      settingsDirectory({'HOME': '/Users/b'}, .macOS),
    );
  });

  test('a command the App menu runs keeps a fixed key of another area', () {
    const keys = Keys(.keyF, meta: true);
    expect(reserved(.newSession, keys), 'Find in the document');
  });

  test('shortcuts of a newer version are told and kept', () async {
    await file.parent.create(recursive: true);
    await file.writeAsString('{"version":2}');
    expect(await store.load(), isNull);
    expect(told.single, startsWith('Could not read shortcuts.json: '));
    await store.save(.standard());
    expect(await store.load(), isNotNull);
    expect(await File('${file.path}.unread').readAsString(), '{"version":2}');
  });

  test('settings kept with the Liquid key open with ordinary keys', () async {
    Future<ShortcutSettings> opened(Map<String, Object?> json) async {
      await store.save(.standard());
      await file.writeAsString(jsonEncode({'version': 1, ...json}));
      return (await store.load())!;
    }

    Map<String, Object?> custom(Map<Command, List<String>> changes) => {
      'base': 'liquidKey',
      'liquidKey': true,
      'changes': {
        for (final MapEntry(:key, :value) in changes.entries) key.name: value,
      },
    };
    final e = const Keys(.keyE, meta: true);
    final d = Command.diff.keys!;
    final n = Command.newSession.keys!;
    final kept = custom({
      .diff: ['liquid+0x65', d.encode()],
      .usage: [e.encode(), 'liquid+0x75'],
      .terminal: ['liquid+0x6a'],
      .focusInput: [n.encode()],
      .newSession: ['liquid+0x6e'],
      .browser: [],
    });

    final own = await opened({'profile': 'custom', 'custom': kept});
    expect(own.profile, Profile.custom);
    expect(own.changes, {
      Command.usage: [e],
      Command.focusInput: [n],
      Command.newSession: isEmpty,
      Command.browser: isEmpty,
    });
    expect(own.bindings(.terminal), [Command.terminal.keys]);

    final chosen = await opened({'profile': 'liquidKey', 'custom': kept});
    expect(chosen.profile, Profile.standard);
    expect(chosen.choose(.custom), own);
    expect(told, isEmpty);

    await (await ShortcutController.load(store)).change(own);
    expect(await store.load(), own);
  });
}
