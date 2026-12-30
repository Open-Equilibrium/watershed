import 'dart:io';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/workspace/css/css_box.dart';
import 'package:liquid/src/workspace/css/css_fonts.dart';
import 'package:liquid/src/workspace/css/css_ink.dart';
import 'package:liquid/src/workspace/css/css_inline.dart';
import 'package:liquid/src/workspace/css/css_scene.dart';
import 'package:liquid/src/workspace/css/css_shape.dart';

import 'css_kit.dart';

const _own = {
  'app-font-kern': 'test/css_conformance/ahem-kern.ttf',
  'app-font-serif': 'assets/fonts/liquid-serif-bold.ttf',
};

final _fonts = {
  if (Platform.isMacOS) ...{
    '.AppleSystemUIFont': '/System/Library/Fonts/SFNS.ttf',
    'SF Arabic': '/System/Library/Fonts/SFArabic.ttf',
  },
};

Box _text(List<Object?> children, List<Map<String, Object?>> styles) {
  final scene = Scene(AppInk(fonts: const CssFonts(), images: (_) => null));
  addTearDown(scene.dispose);
  scene.update({
    ...el('p', 0, 0, children),
    'css': {'styles': styles},
  });
  return scene.root!.all.firstWhere((box) => box.isText);
}

TextShaper _shaper() =>
    TextShaper(AppInk(fonts: const CssFonts(), images: (_) => null));

List<Object?> _seen(List<Line> lines) => [
  for (final line in lines) ...[
    (line.width, line.forced, line.back),
    for (final unit in line.units)
      (
        (unit.piece, unit.from, unit.to, unit.width, unit.space),
        (unit.ends, unit.forced, unit.tab, unit.kern, unit.dash, unit.sign),
        (unit.level, unit.back, unit.hangs, unit.torn, unit.lapped),
      ),
  ],
];

void main() {
  setUpAll(() async {
    for (final MapEntry(key: name, value: path) in _own.entries) {
      final bytes = ByteData.sublistView(File(path).readAsBytesSync());
      await (FontLoader(name)..addFont(Future.value(bytes))).load();
    }
    for (final MapEntry(key: name, value: path) in _fonts.entries) {
      final file = File(path);
      if (!file.existsSync()) continue;
      final bytes = ByteData.sublistView(file.readAsBytesSync());
      await (FontLoader(name)..addFont(Future.value(bytes))).load();
    }
  });

  const arabic = 'السلام عليكم ورحمة الله وبركاته لا إله بِسْمِ ٱللَّهِ ب‍ ـه';
  const latin = 'office affluent waffle fjord AVATAR To Ty fi, ffi. Tex fl';
  final cases = <String, (List<Object?>, Map<String, Object?>)>{
    'Arabic': ([arabic], {'direction': 'rtl'}),
    'spaced ligatures': (
      [latin],
      {
        'font-faces': ['app-font-serif'],
        'letter-spacing': -1.25,
        'word-spacing': 4,
      },
    ),
    'kerning': (
      ['abababab cdcdcdcd efefefef ghghghgh abcdefgh'],
      {
        'font-faces': ['app-font-kern'],
        'word-break': 'break-all',
      },
    ),
    'kept spaces': (
      ['a  bc   def \n gh\tij  k   lmnop'],
      const {'white-space': 'pre-wrap'},
    ),
    'letters side by side': (
      ['漢字、「仮名」。混じり文です。日本語のテキスト'],
      const {'text-align': 'justify'},
    ),
    'a long cluster': (
      ['${'\u1100' * 60} 가나 ${'\u1100' * 9}\u1161\u11a8 end'],
      const {},
    ),
    'short and long clusters': (
      [
        'a\u0301b\u0301c\u0301d\u0301 🇦🇹🇩🇪🇦🇹x 👩‍👩‍👧👩‍👩‍👧 ab\u1100\u1100\u1100c \u0600\u06001',
      ],
      const {'word-break': 'break-all'},
    ),
    'upright letters': (
      ['縦書き。日本語のabcテキスト、「二〇二六」年です def'],
      const {'writing-mode': 'vertical-rl'},
    ),
    'torn words': (
      ['incomprehensibilities and $arabic'],
      const {'overflow-wrap': 'anywhere'},
    ),
    'soft hyphens': (
      ['in\u00adcom\u00adpre\u00adhen\u00adsi\u00adbil\u00adi\u00adties of'],
      const {},
    ),
    'mixed directions': (
      ['abc אבג (def) 12 $arabic ghi 34 שלום xyz'],
      const {},
    ),
    'inline elements': (
      [
        'plain of',
        el('b', 1, 1, ['fice bold wor']),
        'ds $arabic ',
        el('i', 2, 2, ['padded inline text']),
        ' and the rest of it',
      ],
      const {'text-align': 'justify'},
    ),
  };

  for (final MapEntry(key: name, value: (children, style)) in cases.entries) {
    test('$name: a kept width breaks lines as reading it again does', () {
      final box = _text(children, [
        {'display': 'block', 'font-size': 13, ...style},
        {'display': 'inline', 'font-size': 13, 'font-weight': 700},
        {
          'display': 'inline',
          'font-size': 13,
          'padding-left': 3,
          'padding-right': 3,
        },
      ]);
      final (pieces, base) = (box.pieces!, box.parent!.style);
      final shaper = _shaper();
      final units = unitsOf(pieces, shaper, base);
      final again = [for (final unit in units) unit.moved(0)];
      for (final Unit(:piece, :from, :begins, :begun) in units) {
        if (begun == 0) continue;
        final Piece(:text, :style) = pieces[piece];
        final whole = _shaper().shape(text, style);
        expect(begins, whole.between(from, begun));
      }
      var (opened, kept) = (0, 0);
      LineBreaker breaker(List<Unit> units, TextShaper shaper) => LineBreaker(
        pieces,
        shaper,
        (piece) => pieces[piece].fills ? 9 : 3,
        units,
        base,
      );
      for (var room = 8.0; room < 420; room += 5.5) {
        final lines = breaker(units, shaper).lines(room, indent: 2);
        final reread = breaker(again, _shaper()).lines(room, indent: 2);
        expect(_seen(lines), _seen(reread));
        final first = [for (final line in lines.skip(1)) line.units.first];
        opened += first.where((unit) => unit.from > 0).length;
        kept += first.where((unit) => unit.begun > 0).length;
      }
      expect(opened, greaterThan(20));
      expect(kept, greaterThan(20));
    });
  }
}
