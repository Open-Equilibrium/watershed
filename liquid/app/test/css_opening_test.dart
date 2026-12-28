import 'dart:io';
import 'dart:math' as math;

import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart' show CharacterRange;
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

int _third(String text, int from, int to) {
  final range = CharacterRange.at(text, from)..moveNext(3);
  return math.min(range.stringBeforeLength + range.current.length, to);
}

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
      for (final least in [false, true]) {
        for (var room = 8.0; room < 420; room += 5.5) {
          List<Line> broken(List<Unit> units, TextShaper shaper) => LineBreaker(
            pieces,
            shaper,
            (piece) => pieces[piece].fills ? 9 : 3,
            units,
            base,
          ).lines(room, least: least, indent: 2);
          final lines = broken(units, shaper);
          expect(_seen(lines), _seen(broken(again, _shaper())));
          final first = [for (final line in lines.skip(1)) line.units.first];
          opened += first.where((unit) => unit.from > 0).length;
          if (!least) kept += first.where((unit) => unit.begun > 0).length;
        }
      }
      expect(opened, greaterThan(20));
      expect(kept, greaterThan(20));
    });
  }

  (List<Piece>, List<Unit>, List<Line>) broken(
    String text,
    Map<String, Object?> style,
    double Function(double Function(String text) wide) room,
  ) {
    final box = _text(
      [text],
      [
        {'display': 'block', 'font-size': 20, ...style},
      ],
    );
    final (pieces, base, shaper) = (box.pieces!, box.parent!.style, _shaper());
    final units = unitsOf(pieces, shaper, base);
    final lines = LineBreaker(
      pieces,
      shaper,
      (_) => 0,
      units,
      base,
    ).lines(room((text) => shaper.shape(text, pieces.single.style).width));
    return (pieces, units, lines);
  }

  for (final (name, family, first, second) in [
    ('a kerned pair', 'app-font-kern', 'a', 'b'),
    ('a ligature', 'app-font-serif', 'f', 'i'),
  ]) {
    test('a line that starts inside $name is as wide as its letters', () {
      final pair = '$first$second';
      final (pieces, units, lines) = broken('$pair$pair$pair', {
        'font-faces': [family],
        'font-size': 80,
        'word-break': 'break-all',
      }, (wide) => wide('$pair$pair') - 1);
      Shaped shaped(String text) => _shaper().shape(text, pieces.single.style);
      final (joined, one, two) = (shaped(pair), shaped(first), shaped(second));
      expect((units[1].width - two.width).abs(), greaterThan(1));
      if (first == 'f') {
        expect((one.width - two.width).abs(), greaterThan(1));
        expect(joined.between(0, 1), closeTo(joined.between(1, 2), 1e-3));
      }
      expect([for (final line in lines) line.units.first.from], [0, 3]);
      expect(lines.last.units.first.begins, units[3].width);
      expect(lines.last.width, closeTo(shaped('$second$pair').width, 0.05));
    });
  }

  test('a line after a forced break opens with its kept width', () {
    const rows = ['cd', 'abab ef', 'fgh', 'efab'];
    final (pieces, units, lines) = broken(rows.join('\n'), {
      'font-faces': ['app-font-kern'],
      'white-space': 'pre',
    }, (wide) => wide('ab'));
    final whole = _shaper().shape(pieces.single.text, pieces.single.style);
    expect(units.where((unit) => unit.ends), isEmpty);
    expect(lines, hasLength(rows.length));
    var at = 0;
    for (final (index, line) in lines.indexed) {
      final (text, unit) = (rows[index], line.units.first);
      expect(unit.from, at);
      if (at > 0) {
        final to = _third(pieces.single.text, at, at + text.length);
        expect(unit.begins, whole.between(at, to));
      }
      final alone = _shaper().shape(text, pieces.single.style).width;
      expect(line.width, closeTo(alone, 0.05));
      at += text.length + 1;
    }
  });

  for (final way in ['horizontal-tb', 'vertical-rl']) {
    test('a line that starts inside a $way cluster is as wide as read', () {
      final text = _text(
        ['\u{1f1e6}\u{1f1f9}\u200d\u0915   x'],
        [
          {
            'display': 'block',
            'font-size': 16,
            'white-space': 'pre-wrap',
            'line-break': 'anywhere',
            'writing-mode': way,
            'text-orientation': 'upright',
          },
        ],
      );
      final (pieces, base) = (text.pieces!, text.parent!.style);
      final units = unitsOf(pieces, _shaper(), base);
      final lines = LineBreaker(pieces, _shaper(), (_) => 0, units, base);
      expect([for (final line in lines.lines(32)) line.width], [16, 32, 16]);
    });
  }
}
