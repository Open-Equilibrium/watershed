import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/theme/theme.dart';

import 'focus_kit.dart';

Finder keyed(String name) => find.byKey(Key(name));

void expectText(String text) => expectOne(find.text(text));

void expectNoText(String text) => expectNone(find.text(text));

void expectTexts(List<String> shown, {List<String> none = const []}) {
  shown.forEach(expectText);
  none.forEach(expectNoText);
}

void expectTextWith(Pattern part) => expectOne(find.textContaining(part));

void expectNoTextWith(Pattern part) => expectNone(find.textContaining(part));

Future<void> tapText(WidgetTester tester, String text) =>
    tap(tester, find.text(text));

Future<void> tapTexts(WidgetTester tester, List<String> texts) async {
  for (final text in texts) {
    await tapText(tester, text);
  }
}

Future<void> pressKeys(
  WidgetTester tester,
  List<LogicalKeyboardKey> keys,
) async {
  for (final pressed in keys) {
    await key(tester, pressed);
  }
}

Future<void> pressDone(WidgetTester tester) async {
  await tester.testTextInput.receiveAction(.done);
  await tester.pumpAndSettle();
}

Future<void> letArrive(WidgetTester tester, Completer<Object?> held) async {
  held.complete();
  await tester.pumpAndSettle();
}

Future<void> tapAndPump(WidgetTester tester, Finder finder) async {
  await tester.tap(finder);
  await tester.pump();
}

Future<void> keyAndPump(WidgetTester tester, LogicalKeyboardKey key) async {
  await tester.sendKeyEvent(key);
  await tester.pump();
}

Finder around(Finder inner, Finder outer) =>
    find.ancestor(of: inner, matching: outer);

Future<void> showAlone(WidgetTester tester, Widget home) =>
    tester.pumpWidget(MaterialApp(theme: liquidTheme(.light), home: home));
