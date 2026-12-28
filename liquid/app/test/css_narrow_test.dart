import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/workspace/css/css_box.dart';
import 'package:liquid/src/workspace/css/css_fonts.dart';
import 'package:liquid/src/workspace/css/css_ink.dart';
import 'package:liquid/src/workspace/css/css_inline.dart';
import 'package:liquid/src/workspace/css/css_scene.dart';
import 'package:liquid/src/workspace/css/css_shape.dart';

import 'css_kit.dart';

void main() {
  (Box, Scene) paragraph(List<Object> children, Map<String, Object?> style) {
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

  test('every line of a text wider than its box takes a letter', () {
    for (final letters in const [
      ['\u0600', 'a'],
      ['\ua960', '\ua960'],
      ['e\u0301', '👩‍👩‍👧', '🇦🇹'],
    ]) {
      final (box, scene) = paragraph([letters.join()], const {});
      final (pieces, base) = (box.pieces!, box.parent!.style);
      final shaper = TextShaper(scene.ink);
      final units = unitsOf(pieces, shaper, base);
      final lines = LineBreaker(pieces, shaper, (_) => 0, units, base).lines(
        1,
        rooms: (made) => made > letters.length ? fail('No end: $letters') : 1,
      );
      expect([
        for (final line in lines)
          for (final unit in line.units)
            pieces[unit.piece].text.substring(unit.from, unit.to),
      ], letters);
    }
  });
}
