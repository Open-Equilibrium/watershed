import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/workspace/css/css_box.dart';
import 'package:liquid/src/workspace/css/css_fonts.dart';
import 'package:liquid/src/workspace/css/css_ink.dart';
import 'package:liquid/src/workspace/css/css_inline.dart';
import 'package:liquid/src/workspace/css/css_layout_native.dart'
    show maxContent;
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
