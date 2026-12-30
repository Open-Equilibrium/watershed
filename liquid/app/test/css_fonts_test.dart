import 'dart:async';
import 'dart:io';
import 'dart:typed_data';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/workspace/app_view.dart';
import 'package:liquid/src/workspace/css/css_assets.dart';
import 'package:liquid/src/workspace/css/css_fonts.dart';
import 'package:liquid/src/workspace/css/css_limits.dart';
import 'package:liquid/src/workspace/css/css_style.dart';

import 'css_kit.dart';
import 'focus_kit.dart';

final _ahem = File('test/css_conformance/Ahem.ttf').readAsBytesSync();

Map<String, Object?> _face(String family, String file) => {
  'family': family,
  'file': file,
  'place': 'styles.css:1:1',
};

final _text = el('p', 0, 0, const ['XXXX']);

List<Object?> _own(int index) => [
  [index],
  400,
  100,
  0,
  false,
  false,
];

List<Object?> _in(int index) => [
  {
    'display': 'inline-block',
    'font-faces': [_own(index), 'serif'],
    'font-size': 20,
    'line-height': 1,
  },
];

extension on CssKit {
  String shown(int index) =>
      state.scene.ink.fonts.pick([_own(index), 'Georgia'], 0x20).families.first;

  Future<void> settle() =>
      answer(tester, 'The end of every font check', () => !state.loading);
}

void main() {
  test('plain letters choose no font one by one', () {
    int chosen(String text) {
      final faces = Counted<Object?>(['Helvetica']);
      expect(const CssFonts().varies(faces, text), isFalse);
      return faces.reads;
    }

    expect(chosen('a'), greaterThan(0));
    expect(chosen('Ordinary words, 98.4 % café' * 20), chosen('a'));
  });

  test('a letter and its vowel sign keep one space between them', () {
    final style = CssStyle(const {
      'font-faces': ['system-ui'],
      'font-size': 17,
    });
    final fonts = CssFonts();
    final words = 'कम पूरी'.runes.toSet();
    final parts = style.spans('कम पूरी', fonts, strangers: words).toList();
    expect([for (final (text, _) in parts) text].join(), 'कम पूरी');
    final spaces = {for (final (text, own) in parts) text: own.letterSpacing};
    expect(spaces['क'], closeTo(-0.018 * 17, 1e-3));
    expect(spaces['ू'], 0);
  });

  testWidgets('text shows in the next family until its font is checked', (
    tester,
  ) async {
    final kit = CssKit(tester);
    final checked = Completer<BridgeAppFonts>();
    final asked = <List<String>>[];
    kit.workspace.fonts = (files, held) {
      asked.add(files);
      return checked.future;
    };
    await kit.show(
      _text,
      _in(0),
      fonts: [_face('Mark', 'a.ttf'), _face('Mark', 'b.ttf')],
    );
    expect(asked, [
      ['a.ttf'],
      ['b.ttf'],
    ]);
    expect(find.byKey(const Key('refused')), findsNothing);
    expect(kit.shown(0), 'Georgia');
    checked.complete(BridgeAppFonts(key: 'mark', fonts: [_ahem]));
    await kit.settle();
    expect(kit.shown(0), startsWith('app-font-'));
  });

  testWidgets('a refused, failed or oversize font leaves the next family', (
    tester,
  ) async {
    final kit = CssKit(tester);
    kit.workspace.fonts = (files, held) async => switch (files.first) {
      'refused.ttf' => const BridgeAppFonts(key: 'refused', fonts: []),
      'failed.ttf' => throw 'the App worker did not start',
      'large.ttf' => BridgeAppFonts(
        key: 'large',
        fonts: [Uint8List(maxAppFontBytes + 1)],
      ),
      _ => BridgeAppFonts(key: files.first, fonts: [_ahem]),
    };
    await kit.show(
      _text,
      _in(3),
      fonts: [
        _face('Refused', 'refused.ttf'),
        _face('Failed', 'failed.ttf'),
        _face('Large', 'large.ttf'),
        for (var index = 3; index < maxAppFonts; index++)
          _face('Last', 'last.ttf'),
        _face('Beyond', 'beyond.ttf'),
      ],
    );
    await kit.settle();
    for (final index in [0, 1, 2, maxAppFonts]) {
      expect(kit.shown(index), 'Georgia');
    }
    expect(kit.shown(3), startsWith('app-font-'));
  });

  testWidgets('a font whose check did not end is checked again later', (
    tester,
  ) async {
    final kit = CssKit(tester);
    var tries = 0;
    kit.workspace.fonts = (files, held) async => ++tries < 3
        ? throw 'its check took longer than 5000 ms'
        : BridgeAppFonts(key: 'slow', fonts: [_ahem]);
    await kit.show(_text, _in(0), fonts: [_face('Slow', 'slow.ttf')]);
    expect((tries, kit.shown(0)), (1, 'Georgia'));
    await tester.pump(const Duration(seconds: 5));
    await tester.pump(const Duration(seconds: 10));
    await kit.settle();
    expect((tries, kit.shown(0)), (3, 'app-font-slow'));
  });

  testWidgets('a view that opens beside another waits for the same font', (
    tester,
  ) async {
    final hand = File('assets/fonts/excalifont.ttf').readAsBytesSync();
    final workspace = CssWorkspace()
      ..fonts = (_, _) async => BridgeAppFonts(key: 'hand', fonts: [hand]);
    double width(String family) {
      final painter = TextPainter(
        text: TextSpan(
          text: 'mill',
          style: TextStyle(fontFamily: family, fontSize: 20),
        ),
        textDirection: .ltr,
      )..layout();
      return painter.width;
    }

    final widths = <double>[];
    for (var view = 1; view <= 2; view++) {
      final app = AppView(workspace, page: 'p', block: 'b', refused: (_) {});
      CssAssets(
        app,
        (fonts) =>
            widths.add(width(fonts.pick([_own(0)], 0x20).families.first)),
      ).declare([_face('Hand', 'a.ttf')]);
    }
    await answer(tester, 'The font of both views', () => widths.length >= 2);
    expect(widths, hasLength(2));
    expect(widths.toSet(), hasLength(1));
    expect(widths.first, isNot(width('none')));
  });
}
