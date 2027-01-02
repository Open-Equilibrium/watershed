import 'dart:ui';

import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/oval.dart';
import 'package:liquid/src/whiteboard/board.dart';
import 'package:liquid/src/workspace/css/css_metered.dart';

void main() {
  test('large discs and rings leave the surrounding page visible', () async {
    final recorder = PictureRecorder();
    final raw = Canvas(recorder);
    final canvas = MeteredCanvas(raw, Work())..scale(2);
    final disc = RRect.fromRectAndRadius(
      const Rect.fromLTWH(10, 10, 436.8, 436.8),
      const Radius.circular(218.4),
    );
    final paint = Paint();
    final rect = disc.outerRect;
    for (final draw in <void Function()>[
      () => canvas.drawRRect(disc, paint),
      () => canvas.drawOval(rect, paint),
      () => canvas.drawCircle(rect.center, rect.width / 2, paint),
      () => canvas.drawDRRect(disc, disc.deflate(8), paint),
      () => canvas.drawPath(
        ovalPath(rect),
        paint
          ..style = .stroke
          ..strokeWidth = 8,
      ),
    ]) {
      draw();
      canvas.translate(460, 0);
    }
    final circle = newElement(
      .shape,
      frame: rect,
      shape: .ellipse,
      width: 2,
      color: '#000000',
    );
    raw.translate(rect.left, rect.top);
    raw.drawPath(shapePath(circle, false), paint);
    final picture = recorder.endRecording();
    final image = await picture.toImage(5520, 920);
    final pixels = (await image.toByteData())!;
    int alpha(int x, int y) => pixels.getUint8(4 * (y * image.width + x) + 3);
    for (var dx = 0; dx < image.width; dx += 920) {
      expect(alpha(dx + 64, 64), 0);
      expect(alpha(dx + 456, 26), 255);
      expect(alpha(dx + 456, 456), dx < 2760 ? 255 : 0);
    }
    image.dispose();
    picture.dispose();
  });
}
