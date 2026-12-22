import 'dart:ui';

import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/workspace/css/css_sharp.dart';

Future<List<int>> _alphas(void Function(Canvas canvas) draw, int wide) async {
  final recorder = PictureRecorder();
  draw(Canvas(recorder));
  final image = await recorder.endRecording().toImage(wide, 1);
  final data = await image.toByteData();
  return [for (var at = 0; at < wide; at++) data!.getUint8(at * 4 + 3)];
}

void main() {
  Paint ink() => Paint()..color = const Color(0xff000000);

  test('a rectangle covers its edge dots by its share of them', () async {
    final seen = await _alphas((canvas) {
      canvas.scale(2);
      expect(
        fillSharp(canvas, const Rect.fromLTRB(0.625, 0, 2.2, 2), ink()),
        isTrue,
      );
    }, 6);
    expect(seen, [0, 191, 255, 255, 102, 0]);
  });

  test('a line within one dot shows by its width', () async {
    final line = ink()..strokeWidth = 0.4;
    final path = Path()
      ..moveTo(1.5, -4)
      ..lineTo(1.5, 4);
    final seen = await _alphas((canvas) {
      expect(fillSharp(canvas, straightLine(path, line)!, line), isTrue);
    }, 3);
    expect(seen, [0, 102, 0]);
  });

  test('turned, shaded and whole shapes are left to the canvas', () {
    final canvas = Canvas(PictureRecorder());
    expect(fillSharp(canvas, const Rect.fromLTRB(1, 1, 3, 3), ink()), isFalse);
    canvas.rotate(1);
    expect(
      fillSharp(canvas, const Rect.fromLTRB(1.5, 1, 3, 3), ink()),
      isFalse,
    );
    final bent = Path()
      ..moveTo(0, 0)
      ..lineTo(4, 0)
      ..lineTo(2, 0);
    expect(straightLine(bent, ink()..strokeWidth = 1), isNull);
  });
}
