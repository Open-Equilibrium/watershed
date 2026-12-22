import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/session/pasted_keys.dart';
import 'package:liquid/src/workspace/paste.dart';

import 'chat_kit.dart';
import 'focus_kit.dart';

String fakeLetters(int length) => ('aBCdEFgHJkLMnP' * 9).substring(0, length);

String fakeBody(int length) => ('aB3dEF5gH7jK9mN1' * 9).substring(0, length);

String fakeKey([String seed = '']) =>
    '${'ghp'}_${'$seed${fakeBody(36)}'.substring(0, 36)}';

Finder keyChip(String name) => find.bySemanticsLabel('$name, pasted key');

extension PastedKeysBench on ChatBench {
  List<PastedKey> get keys => state.composerDrafts.keys.items;

  Future<void> paste(String text, {bool plain = false, Finder? into}) async {
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
      SystemChannels.platform,
      (call) async => switch (call.method) {
        'Clipboard.getData' => {'text': text},
        'Clipboard.hasStrings' => {'value': true},
        _ => null,
      },
    );
    final read = readClipboard;
    readClipboard = () async => Pasted(text: text);
    addTearDown(() => readClipboard = read);
    await tap(tester, into ?? composer);
    await press(LogicalKeyboardKey.keyV, shift: plain);
  }
}
