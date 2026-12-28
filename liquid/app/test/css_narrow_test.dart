import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/workspace/css/css_box.dart';
import 'package:liquid/src/workspace/css/css_fonts.dart';
import 'package:liquid/src/workspace/css/css_ink.dart';
import 'package:liquid/src/workspace/css/css_inline.dart';
import 'package:liquid/src/workspace/css/css_layout_native.dart'
    show maxContent;
import 'package:liquid/src/workspace/css/css_lines.dart';
import 'package:liquid/src/workspace/css/css_scene.dart';
import 'package:liquid/src/workspace/css/css_shape.dart';

import 'css_kit.dart';

void main() {
  (Box, Scene) paragraph(
    List<Object> children,
    Map<String, Object?> style, {
    int? first,
  }) {
    final own = {
      'font-size': 10,
      'line-height': 1,
      'font-faces': ['FlutterTest'],
      'overflow-wrap': 'anywhere',
      ...style,
    };
    final scene = Scene(AppInk(fonts: const CssFonts(), images: (_) => null));
    addTearDown(scene.dispose);
    scene.update({
      ...el('p', 0, 0, children),
      'f': ?first,
      'css': {
        'styles': [
          {'display': 'block', ...own},
          {
            'display': 'inline-block',
            'float': 'left',
            'width': 30,
            'height': 10,
          },
          {'display': 'inline', ...own},
        ],
      },
    });
    return (scene.root!.all.firstWhere((box) => box.pieces != null), scene);
  }

  for (final style in const [
    <String, Object?>{},
    {'word-break': 'break-all'},
    {'line-break': 'anywhere'},
  ]) {
    test('rows narrower than a letter end and keep it whole: $style', () {
      const england =
          '🏴\u{e0067}\u{e0062}\u{e0065}\u{e006e}\u{e0067}\u{e007f}';
      final letters =
          'e\u0301 \u1112\u1161\u11ab \ua960\ua960\ud7b0 \uac00 \u0600\u0661 '
                  '\u0e01\u0e31 👩‍👩‍👧 $england 🇦🇹 🇩🇪'
              .split(' ');
      final text = letters.join();
      final cut = text.length - 2;
      final (box, scene) = paragraph([
        text.substring(0, cut),
        text.substring(cut),
      ], style);
      final (pieces, base) = (box.pieces!, box.parent!.style);
      final shaper = TextShaper(scene.ink);
      final units = unitsOf(pieces, shaper, base);
      final lines = LineBreaker(
        pieces,
        shaper,
        (_) => 0,
        units,
        base,
      ).lines(1, rooms: (made) => made > text.length ? fail('No end') : 1);
      expect([
        for (final line in lines)
          [
            for (final unit in line.units)
              pieces[unit.piece].text.substring(unit.from, unit.to),
          ].join(),
      ], letters);
    });
  }

  List<(String, double, double)> rows(Box box) {
    final lines = box.flow!.latest!;
    return [
      for (final row in lines.rows)
        for (final part in lines.beside(row.part).whereType<TextPart>())
          (part.text(box.drawn), part.rect.left, row.top),
    ];
  }

  const pretty = {'text-wrap-style': 'pretty'};
  const justify = {'text-align': 'justify'};
  final float = el('i', 1, 1);
  for (final (name, children, style, width, bands, wanted) in [
    (
      'justified text after a float',
      ['漢字漢字漢字漢', float, '漢字漢字'],
      justify,
      60.0,
      null,
      [('漢字漢字漢字', 0, 0), ('漢', 30, 10), ('漢字', 40, 10), ('漢字', 0, 20)],
    ),
    (
      'justified text after a line break',
      ['漢字漢字漢字漢字漢字漢字', el('br', 1, 2), '漢字漢字漢字漢字'],
      justify,
      60.0,
      null,
      [('漢字漢字漢字', 0, 0), ('漢字漢字漢字', 0, 10), ('漢字漢字漢字', 0, 20), ('漢字', 0, 30)],
    ),
    (
      'a row that starts where the last one ended',
      ['abcdef'],
      {'text-align': 'right'},
      60.0,
      [(y: 0.0, left: 0.0, right: 30.0), (y: 10.0, left: 0.0, right: 60.0)],
      [('abc', 0, 0), ('def', 30, 10)],
    ),
    (
      'pretty words moved below a float',
      ['office a b c d e f'],
      {...pretty, 'overflow-wrap': 'normal'},
      90.0,
      [(y: 0.0, left: 0.0, right: 40.0), (y: 20.0, left: 0.0, right: 90.0)],
      [('office a', 0, 20), ('b c d e f', 0, 30)],
    ),
    (
      'pretty letters moved below a float',
      ['abcdefghijklmnop'],
      pretty,
      60.0,
      [
        (y: 0.0, left: 0.0, right: 60.0),
        (y: 10.0, left: 0.0, right: 1.0),
        (y: 30.0, left: 0.0, right: 60.0),
      ],
      [('abcdef', 0, 0), ('ghijkl', 0, 30), ('mnop', 0, 40)],
    ),
    (
      'pretty words that end where they were planned to',
      ['office a b c'],
      {...pretty, 'overflow-wrap': 'normal'},
      60.0,
      [(y: 0.0, left: 0.0, right: 10.0), (y: 30.0, left: 0.0, right: 60.0)],
      [('office', 0, 30), ('a b c', 0, 40)],
    ),
    (
      'pretty words that start below a float',
      ['a b c d'],
      pretty,
      60.0,
      [(y: 0.0, left: 0.0, right: 1.0), (y: 30.0, left: 0.0, right: 60.0)],
      [('a b', 0, 30), ('c d', 0, 40)],
    ),
    (
      'pretty words after a split word and a line break',
      ['abcdefg', el('br', 1, 2), 'a b c d'],
      pretty,
      60.0,
      null,
      [('abcdef', 0, 0), ('g', 0, 10), ('a b', 0, 20), ('c d', 0, 30)],
    ),
    (
      'an Arabic number sign between Hebrew and Latin letters',
      ['\u05d0\u05d1\u0600ab'],
      const <String, Object?>{},
      140.0,
      null,
      [('\u0600', 0, 0), ('\u05d0\u05d1', 10, 0), ('ab', 30, 0)],
    ),
    (
      'flags alone in right-to-left text',
      [
        '🇦🇹',
        el('b', 1, 2, ['🇩🇪']),
      ],
      {'direction': 'rtl'},
      60.0,
      null,
      [('🇦🇹', 20, 0), ('🇩🇪', 40, 0)],
    ),
  ]) {
    test('rows keep their own text: $name', () {
      final (box, scene) = paragraph(children, style);
      scene.measure.measure(box, width, -1, width, maxContent, -1, bands);
      expect(rows(box), wanted);
    });
  }

  for (final (children, style, width, bands, wanted) in [
    (
      ['abcdefghijkl'],
      const <String, Object?>{},
      60.0,
      [(y: 0.0, left: 0.0, right: 1.0), (y: 30.0, left: 0.0, right: 60.0)],
      [('abcdef', 0, 30), ('ghijkl', 0, 40)],
    ),
    (
      [
        'abcd',
        el('b', 1, 2, ['efgh']),
      ],
      const {'box-decoration-break': 'clone', 'padding-right': 5},
      100.0,
      [
        (y: 0.0, left: 0.0, right: 60.0),
        (y: 10.0, left: 0.0, right: 25.0),
        (y: 20.0, left: 0.0, right: 100.0),
      ],
      [('ab', 0, 10), ('cd', 0, 20), ('efgh', 20, 20)],
    ),
  ]) {
    for (final wrap in ['auto', 'balance', 'pretty']) {
      for (final first in [null, 2]) {
        test('$wrap text below ${bands.length - 1} gaps fills its rows, '
            'first line $first', () {
          final own = {...style, 'text-wrap-style': wrap};
          final (box, scene) = paragraph(children, own, first: first);
          scene.measure.measure(box, width, -1, width, maxContent, -1, bands);
          expect(rows(box), wanted);
        });
      }
    }
  }

  test('a balanced width too large to halve ends', () {
    const width = 1000000000000000128.0;
    final (box, scene) = paragraph(
      ['ab'],
      {'text-wrap-style': 'balance', 'text-indent': 1.1e18},
    );
    scene.measure.measure(box, width, -1, width, maxContent, -1, null);
    expect(box.flow!.latest!.rows, hasLength(2));
  });
}
