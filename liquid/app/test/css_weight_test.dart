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

  test('letters that run into each other stay as light as they are', () async {
    const colour = Color(0xffff8e84);
    final recorder = PictureRecorder();
    final canvas = Canvas(recorder)
      ..drawColor(const Color(0xff201f18), BlendMode.src);
    for (final (:ink, :over) in coatsOf('\u0645\u0635', colour, splits: true)) {
      drawCoat(canvas, over, const Rect.fromLTWH(0, 0, 3, 1), () {
        canvas
          ..drawRect(const Rect.fromLTWH(0, 0, 2, 1), ink)
          ..drawRect(const Rect.fromLTWH(1, 0, 2, 1), ink);
      });
    }
    final image = await recorder.endRecording().toImage(3, 1);
    final dots = (await image.toByteData())!;
    for (var at = 0; at < 3; at++) {
      expect(dots.getUint8(at * 4 + 1), closeTo(0x8e, 2));
      expect(dots.getUint8(at * 4 + 2), closeTo(0x84, 2));
    }
    expect(coatsOf('ab', colour, splits: true).last.over, isNull);
  });
}
