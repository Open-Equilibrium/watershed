import 'dart:async';
import 'dart:io';

import 'package:liquid/src/settings_file.dart';
import 'package:liquid/src/shortcuts/keymap.dart';
import 'package:liquid/src/shortcuts/shortcut_store.dart';

class FakeHost({@override final bool available = true})
    implements LiquidKeyHost {
  final calls = <bool>[];
  Object? failure;

  Completer<void>? gate;

  @override
  Future<void> apply(bool on) async {
    calls.add(on);
    await gate?.future;
    if (failure case final failure?) throw failure;
  }
}

class MemoryStore([var ShortcutSettings? saved]) extends ShortcutStore {
  this : super(SettingsFile(File('unused')));

  @override
  Future<ShortcutSettings?> load() async => saved;

  @override
  Future<void> save(ShortcutSettings settings) async => saved = settings;
}
