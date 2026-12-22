import 'dart:ui';

import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/workspace/css/css_weight.dart';

List<double> _over(List<Paint> inks, double cover, List<double> behind) {
  var under = behind;
  for (final Paint(:color, :blendMode) in inks) {
    final alpha = color.a * cover;
    final kept = blendMode == BlendMode.plus ? 1 : 1 - alpha;
    under = [
      for (final (at, channel) in [color.r, color.g, color.b].indexed)
        channel * alpha + under[at] * kept,
    ];
  }
  return under;
}

void main() {
  test('a glyph edge covers as much as the lightness of its colour asks', () {
    final wanted = {
      const Color(0xff000000): 0.0,
      const Color(0xffffffff): 0.0,
      const Color(0xffff0000): 0.0,
      const Color(0xff6b7280): 0.32,
      const Color(0xff10b981): 0.32,
      const Color(0xffff7369): 0.32,
      const Color(0xff818181): 0.68,
      const Color(0xffa0a0a0): 0.68,
      const Color(0x8010b981): 0.32,
      const Color(0x40818181): 0.68,
    };
    for (final MapEntry(key: colour, value: more) in wanted.entries) {
      final inks = inksOf(colour, splits: true);
      if (more == 0) expect(inks.single.color, colour);
      final solid = _over(inks, 1, [0, 0, 0]);
      for (final (at, channel) in [colour.r, colour.g, colour.b].indexed) {
        expect(solid[at], closeTo(channel * colour.a, 1e-3), reason: '$colour');
      }
      if (colour.a < 1) continue;
      final edge = _over(inks, 0.5, [0, 0, 0]);
      for (final (at, channel) in [colour.r, colour.g, colour.b].indexed) {
        expect(edge[at], closeTo(channel * (0.5 + more / 4), 1e-3));
      }
    }
  });

  test('light glyph masks are used for light colours only', () {
    for (final colour in const [Color(0xff10b981), Color(0xffb0b0b0)]) {
      for (final Paint(:color) in inksOf(colour, splits: true)) {
        final Color(:r, :g, :b) = color;
        expect(0.2126 * r + 0.7152 * g + 0.0722 * b, lessThan(0.5));
      }
    }
    expect(inksOf(const Color(0xff10b981), splits: false), hasLength(1));
  });
}
