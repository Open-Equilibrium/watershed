import 'dart:ui';

import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/workspace/css/css_metered.dart';

void main() {
  test('large discs and rings leave the surrounding page visible', () async {
    final recorder = PictureRecorder();
    final canvas = MeteredCanvas(Canvas(recorder), Work())..scale(2);
    final disc = RRect.fromRectAndRadius(
      const Rect.fromLTWH(10, 10, 436.8, 436.8),
      const Radius.circular(218.4),
    );
    final paint = Paint()..color = const Color(0xffffffff);
    canvas
      ..drawRRect(disc, paint)
      ..translate(460, 0)
      ..drawDRRect(disc, disc.deflate(8), paint)
      ..translate(460, 0)
      ..drawPath(
        ovalPath(disc.outerRect),
        paint
          ..style = .stroke
          ..strokeWidth = 8,
      );
    final picture = recorder.endRecording();
    final image = await picture.toImage(2760, 920);
    final pixels = (await image.toByteData())!;
    int alpha(int x, int y) => pixels.getUint8(4 * (y * image.width + x) + 3);
    for (final dx in [0, 920, 1840]) {
      expect(alpha(dx + 64, 64), 0);
      expect(alpha(dx + 456, 26), 255);
    }
    expect(alpha(456, 456), 255);
    expect(alpha(1376, 456), 0);
    expect(alpha(2296, 456), 0);
    image.dispose();
    picture.dispose();
  });
}
