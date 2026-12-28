import 'dart:async';
import 'dart:io';
import 'dart:typed_data';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/theme/families.dart';
import 'package:liquid/src/workspace/app_view.dart';
import 'package:liquid/src/workspace/css/css_assets.dart';
import 'package:liquid/src/workspace/css/css_fonts.dart';
import 'package:liquid/src/workspace/css/css_limits.dart';
import 'package:liquid/src/workspace/css/css_style.dart';
import 'package:liquid/src/workspace/css/css_symbols.dart';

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

final class _Without(final String gone) implements Families {
  @override
  bool holds(String family) => family != gone;
}

extension on CssKit {
  String shown(int index) =>
      state.scene.ink.fonts.pick([_own(index), 'Georgia'], 0x20).families.first;

  Future<void> settle() =>
      answer(tester, 'The end of every font check', () => !state.loading);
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
    expect(weight('Helvetica', 300), 300);
    expect(weight('Seravek', 500), 500);
    expect(weight('Seravek', 600), 700);
    expect(weight('Superclarendon', 800), 900);
  });

  test('emoji are shown as the App asks', () {
    String shown(String way, String letter) {
      final faces = CssStyle({
        'font-family': ['Georgia'],
        'font-variant-emoji': way,
      }).faces;
      final families = const CssFonts()
          .pick(faces, letter.runes.first)
          .families;
      return families.take(2).join('|');
    }

    expect(
      [
        for (final way in ['normal', 'text', 'emoji', 'unicode'])
          shown(way, '♟'),
      ],
      [
        'Georgia|Menlo',
        'Georgia|Menlo',
        'Apple Color Emoji|Georgia',
        'Georgia|Menlo',
      ],
    );
    expect(shown('text', '☔'), 'Georgia|Apple Symbols');
    expect(shown('text', '⭐'), 'Georgia|STIX Two Math');
    expect(shown('unicode', '⭐'), 'Apple Color Emoji|Georgia');
    expect(shown('emoji', 'a'), startsWith('Georgia'));
  });

  test('a font that macOS only offers for download counts as missing', () {
    String shown(String family) =>
        const CssFonts().pick([family, 'Menlo'], 0x41).families.first;
    expect(shown('Nanum Pen Script'), 'Menlo');
    expect(shown('ヒラギノ角ゴ ProN'), 'ヒラギノ角ゴ ProN');
    expect(shown('gill sans'), 'Gill Sans');
  }, skip: !Platform.isMacOS);

  test('plain letters choose no font one by one', () {
    int chosen(String text) {
      final faces = Counted<Object?>(['Helvetica']);
      expect(const CssFonts().varies(faces, text), isFalse);
      return faces.reads;
    }

    expect(chosen('a'), greaterThan(0));
    expect(chosen('Ordinary words, 98.4 % café' * 20), chosen('a'));
  });

  test('Liquid names no font that is missing, not even one of its own', () {
    final before = Families.system;
    addTearDown(() => Families.system = before);
    List<String> shown(String family, String sign) => const CssFonts()
        .pick([family], sign.runes.first, emoji: sign == '😀')
        .families;
    for (final (family, sign, font) in [
      ('cursive', 'a', 'Apple Chancery'),
      ('fantasy', 'a', 'Papyrus'),
      ('sans-serif', '✂', 'Zapf Dingbats'),
      ('system-ui', '☀', 'Hiragino Sans'),
      ('system-ui', '😀', emojiFont),
      ('serif', 'a', CssFonts.last),
    ]) {
      Families.system = before;
      expect(shown(family, sign), contains(font));
      Families.system = _Without(font);
      expect(shown(family, sign), allOf(isNotEmpty, isNot(contains(font))));
    }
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

  test('only letters of the interface font take its rounded widths', () {
    double space(String family, double share) =>
        CssStyle({
              'font-faces': [family],
              'font-size': 20,
            })
            .spans('a', const CssFonts(), drift: (share, (_) => 0))
            .single
            .$2
            .letterSpacing!;
    for (final (family, more) in [('system-ui', 0.2), ('Gill Sans', 0.0)]) {
      expect(space(family, 0.01), closeTo(space(family, 0) + more, 1e-9));
    }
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

  test('a measured height keeps the exact share its font gives', () {
    for (final (units, part) in [
      (1000, 1050),
      (1000, 285),
      (2048, 1901),
      (2048, 2049),
      (2816, 2728),
    ]) {
      final share = part / units;
      for (final noise in [-2e-7, 0, 2e-7]) {
        expect(
          shareOf(share + noise),
          closeTo(share, units == 2816 ? 1e-5 : 1e-12),
        );
      }
    }
  });

  test('a height halfway between two pixels rounds up', () {
    for (final (share, size, whole) in [(1.05, 30, 32), (1.005, 100, 101)]) {
      expect(wholeOf(share * size), whole);
    }
    expect(wholeOf(31.499), 31);
  });

  test('the height of a font is read from its own bytes', () {
    expect(headOf(_ahem), (
      ascent: 52429 / 65536,
      descent: 13107 / 65536,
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
    expect(kit.shown(0), 'Georgia');
    checked.complete(BridgeAppFonts(key: 'mark', fonts: [_ahem]));
    await kit.settle();
    expect(kit.shown(0), startsWith('app-font-'));
  });

  testWidgets('a local() font that is not installed gives way to the next '
      'source', (tester) async {
    final asked = <String>[];
    final kit = CssKit(tester)
      ..workspace.fonts = (files, held) async {
        asked.addAll(files);
        return BridgeAppFonts(key: 'local', fonts: [_ahem]);
      };
    Map<String, Object?> local(String family, String? file) => {
      ..._face('Mark', ''),
      'file': file,
      'local': [family, 400, false],
    };
    await kit.show(
      _text,
      _in(0),
      fonts: [
        local('Nanum Pen Script', null),
        local('Nanum Pen Script', 'a.ttf'),
        local('Menlo', 'b.ttf'),
      ],
    );
    await kit.settle();
    expect(kit.shown(0), 'Georgia');
    expect(kit.shown(1), startsWith('app-font-'));
    expect(kit.shown(2), 'Menlo');
    expect(asked, ['a.ttf']);
  }, skip: !Platform.isMacOS);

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
