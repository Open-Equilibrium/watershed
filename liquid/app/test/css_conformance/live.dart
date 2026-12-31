import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/workspace/css/css_box.dart';

import 'cases.dart';
import 'page.dart';
import 'worker.dart';

final class LiveApps() {
  late AppWorker _worker;

  void start() {
    setUpAll(() async => _worker = await AppWorker.start());
    tearDownAll(() => _worker.stop());
  }

  Future<LiveApp> open(
    WidgetTester tester,
    String view, {
    String css = '',
    Widget Function(Widget app)? around,
  }) async {
    final item = Case('live', 'live\n$css\n---\n$view');
    final files = filesOf(item);
    final loaded = await tester.runAsync(() => _worker.load(files));
    expect(loaded!['status'], 'loaded', reason: '$loaded');
    final page = CasePage(
      tester,
      _worker,
      item,
      600,
      dark: false,
      scale: 1,
      around: around,
    );
    await page.open(files);
    addTearDown(page.close);
    expect(page.refusal, isNull);
    return LiveApp(tester, page);
  }
}

final class const LiveApp(final WidgetTester tester, final CasePage page) {
  Box box(String name) => page.pick('.$name');

  Object? prop(String name, String prop) => box(name).props[prop];

  Object? value(String name) => prop(name, 'value');

  String text(String name) => [
    for (final box in box(name).all)
      for (final piece in box.pieces ?? const <Piece>[])
        if (piece.kind == .text) piece.text,
  ].join();

  Iterable<Box> parts(String name, String part) =>
      box(name).all.where((inner) => inner.tag == '::$part');

  Rect rect(Box box) => page.bounds(box);

  Future<void> tapAt(Offset at) async {
    await tester.tapAt(at, kind: .mouse);
    await rest();
  }

  Future<void> tap(Box box) => tapAt(rect(box).center);

  Future<void> press(String name) => tap(box(name));

  Future<void> rest() async {
    await page.rest();
    expect(page.refusal, isNull);
  }

  Future<void> keys(List<Object> keys) async {
    for (final key in keys) {
      if (key case final String letters) {
        for (final letter in letters.split('')) {
          await tester.sendKeyEvent(_letters[letter]!, character: letter);
          await rest();
        }
      } else {
        await tester.sendKeyEvent(key as LogicalKeyboardKey);
        await rest();
      }
    }
  }

  static final _letters = {
    for (var digit = 0; digit < 10; digit++)
      '$digit': LogicalKeyboardKey(0x30 + digit),
    for (var at = 0; at < 26; at++)
      String.fromCharCode(0x61 + at): LogicalKeyboardKey(0x61 + at),
    ' ': LogicalKeyboardKey.space,
    '-': LogicalKeyboardKey.minus,
  };
}
