import 'package:flutter/gestures.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/pasted_keys/pasted_keys.dart';
import 'package:liquid/src/workspace/paste.dart';

import 'chat_kit.dart';
import 'focus_kit.dart';

String fakeLetters(int length) => ('aBCdEFgHJkLMnP' * 9).substring(0, length);

String fakeBody(int length) => ('aB3dEF5gH7jK9mN1' * 9).substring(0, length);

String fakeKey([String seed = '']) =>
    '${'ghp'}_${'$seed${fakeBody(36)}'.substring(0, 36)}';

Finder keyChip(String name) => find.bySemanticsLabel('$name, pasted key');

Future<void> pasteInto(
  WidgetTester tester,
  Finder field,
  String text, {
  bool plain = false,
  bool fromMenu = false,
}) async {
  tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
    SystemChannels.platform,
    (call) async => switch (call.method) {
      'Clipboard.getData' => {'text': text},
      'Clipboard.hasStrings' => {'value': fromMenu},
      _ => null,
    },
  );
  final read = readClipboard;
  readClipboard = () async => Pasted(text: text);
  addTearDown(() => readClipboard = read);
  await tap(
    tester,
    field,
    buttons: fromMenu ? kSecondaryButton : kPrimaryButton,
  );
  if (fromMenu) {
    final click = await tester.startGesture(
      tester.getCenter(find.text('Paste')),
      kind: PointerDeviceKind.mouse,
    );
    await tester.pump();
    await click.up();
    await tester.pumpAndSettle();
    return;
  }
  if (plain) await tester.sendKeyDownEvent(.shiftLeft);
  await chord(tester, .metaLeft, .keyV);
  if (plain) await tester.sendKeyUpEvent(.shiftLeft);
}

extension PastedKeysBench on ChatBench {
  List<PastedKey> get keys => state.composerDrafts.keys.items;

  Future<void> paste(String text, {bool plain = false, Finder? into}) =>
      pasteInto(tester, into ?? composer, text, plain: plain);
}
