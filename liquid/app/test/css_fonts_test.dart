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
import 'package:liquid/src/workspace/css/css_symbols.dart';

import 'css_kit.dart';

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
      state.scene.ink.fonts.pick([_own(index), 'Next'], 0x20).families.first;

  Future<void> settle() async {
    await tester.runAsync(
      () => Future<void>.delayed(const Duration(milliseconds: 50)),
    );
    await tester.pump();
  }
}

void main() {
  test('letters of other scripts are spaced as their system font is', () {
    final spaces = {
      for (final letter in ['ж', 'א', 'ა', 'क', 'ক', 'ಕ', 'ب', 'ก', '水'])
        letter: tracksOf(letter.runes.first),
    };
    expect(spaces, {
      for (final letter in ['ж', 'א', 'ა']) letter: '',
      for (final letter in ['क', 'ক', 'ಕ']) letter: indian,
      for (final letter in ['ب', 'ก', '水']) letter: null,
    });
    final fonts = CssFonts();
    expect(fonts.track(indian, 17), closeTo(0.02 - 0.038, 1e-6));
    expect(fonts.track(indian, 60), closeTo(-0.01 - 0.038, 1e-6));
  });

  test('a family takes any spelling and its own heaviest weight', () {
    int weight(String family, int wanted) => CssStyle({
      'font-faces': [family],
      'font-weight': wanted,
    }).text(CssFonts()).fontWeight!.value;
    expect(weight('Arial', 900), 800);
    expect(weight('gill sans', 900), 900);
    expect(weight('helvetica neue', 600), weight('Helvetica Neue', 600));
    expect(weight('Helvetica Neue', 600), 700);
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

  test('a letter with several marks stays in one piece', () {
    final style = CssStyle(const {
      'font-faces': ['system-ui'],
      'font-size': 17,
    });
    final fonts = CssFonts();
    final codes = 'जोड़ें'.runes.toSet();
    final parts = style.spans('जोड़ें', fonts, strangers: codes).toList();
    expect([for (final (text, _) in parts) text], ['जोड़ें']);
  });

  test('the height of a font is read from its own bytes', () {
    expect(headOf(_ahem), (
      ascent: shareOf(0.8),
      descent: shareOf(0.2),
      gap: 0,
    ));
    for (final length in [0, 11, 12, 40, 200, 260]) {
      expect(headOf(_ahem.sublist(0, length)), isNull);
    }
    final wild = Uint8List.fromList(_ahem)..fillRange(20, 24, 255);
    expect(() => headOf(wild), returnsNormally);
    expect(headOf(Uint8List(64)..[5] = 9), isNull);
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
    expect(kit.shown(0), 'Next');
    checked.complete(BridgeAppFonts(key: 'mark', fonts: [_ahem]));
    await kit.settle();
    expect(kit.shown(0), startsWith('app-font-'));
  });

  testWidgets('a kept font is named again and not sent again', (tester) async {
    final held = <List<String>>[];
    Future<BridgeAppFonts> answer(List<String> files, List<String> kept) async {
      held.add(kept);
      return BridgeAppFonts(
        key: 'kept',
        fonts: kept.contains('kept') ? [] : [_ahem],
      );
    }

    final first = CssKit(tester)..workspace.fonts = answer;
    await first.show(_text, _in(0), fonts: [_face('Kept', 'a.ttf')]);
    await first.settle();
    final name = first.shown(0);
    await tester.pumpWidget(const SizedBox());

    final second = CssKit(tester)..workspace.fonts = answer;
    await second.show(_text, _in(0), fonts: [_face('Kept', 'a.ttf')]);
    await second.settle();
    expect(second.shown(0), name);
    expect(held.last, contains('kept'));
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
      expect(kit.shown(index), 'Next');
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
    expect((tries, kit.shown(0)), (1, 'Next'));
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
    await tester.runAsync(
      () => Future<void>.delayed(const Duration(milliseconds: 100)),
    );
    expect(widths, hasLength(2));
    expect(widths.toSet(), hasLength(1));
    expect(widths.first, isNot(width('none')));
  });
}
