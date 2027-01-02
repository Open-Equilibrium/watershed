import 'dart:async';
import 'dart:convert';

import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/private_text.dart';

class FakePrivateText([Map<String, List<int>>? files])
    extends Fake
    implements LiquidPrivateText {
  this : files = files ?? {};

  final Map<String, List<int>> files;
  final aside = <String>[];
  final changed = <String>{};
  final failures = <String, Object>{};
  final gates = <String, Completer<void>>{};

  void changeDraft(void Function(Map<String, dynamic>) change) {
    const name = 'composer-drafts';
    final data = jsonDecode(utf8.decode(files[name]!));
    change(data['drafts'].single);
    files[name] = utf8.encode(jsonEncode(data));
  }

  void _refuse(String call) {
    if (failures[call] case final failure?) throw failure;
  }

  @override
  Future<List<String>> names() async => [...files.keys];

  @override
  Future<BridgePrivateText> read({required String name}) async {
    await gates['read $name']?.future;
    _refuse('read $name');
    if (changed.remove(name)) {
      return BridgePrivateText(setAside: await setAside(name: name));
    }
    final text = files[name];
    return BridgePrivateText(text: text == null ? null : .fromList(text));
  }

  @override
  Future<void> write({required String name, required List<int> text}) async {
    await gates['write']?.future;
    _refuse('write');
    files[name] = text;
    _refuse('sync');
  }

  @override
  Future<void> remove({required String name}) async {
    _refuse('remove');
    files.remove(name);
  }

  @override
  Future<String> setAside({required String name}) async {
    files.remove(name);
    aside.add(name);
    return '/liquid/private-text/$name.unreadable-1';
  }

  @override
  void dispose() {}
}
