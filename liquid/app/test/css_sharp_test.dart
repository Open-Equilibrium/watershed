import 'dart:ui';

import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/workspace/css/css_box.dart';
import 'package:liquid/src/workspace/css/css_control.dart';
import 'package:liquid/src/workspace/css/css_native.dart';
import 'package:liquid/src/workspace/css/css_sharp.dart';
import 'package:liquid/src/workspace/css/css_style.dart';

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

  test('a rectangle in a picture set down between dots', () async {
    const rect = Rect.fromLTRB(1.25, 0, 3.75, 1);
    final seen = await _alphas((canvas) {
      canvas.translate(0.75, 0);
      final recorder = PictureRecorder();
      final inner = Canvas(recorder);
      expect(
        fillSharp(inner, rect, ink(), away: const Offset(0.75, 0)),
        isTrue,
      );
      canvas.drawPicture(recorder.endRecording());
    }, 6);
    expect(seen, [0, 0, 255, 255, 128, 0]);
  });

  test('a line within one dot shows by its width', () async {
    final line = ink()..strokeWidth = 0.4;
    final path = Path()
      ..moveTo(1.5, -4)
      ..lineTo(1.5, 4);
    final seen = await _alphas((canvas) {
      expect(
        fillSharp(canvas, straightLines(path, line)!.single, line),
        isTrue,
      );
    }, 3);
    expect(seen, [0, 102, 0]);
  });

  test('each straight line of a path shares its own dots', () async {
    final path = Path()
      ..moveTo(1.25, -4)
      ..lineTo(1.25, 4)
      ..moveTo(4.75, -4)
      ..lineTo(4.75, 4);
    final line = ink()..strokeWidth = 1;
    final seen = await _alphas((canvas) {
      for (final band in straightLines(path, line)!) {
        fillSharp(canvas, band, line);
      }
    }, 6);
    expect(seen, [64, 191, 0, 0, 191, 64]);
    line.color = const Color(0x80000000);
    expect(straightLines(path, line), isNull);
  });

  test('a frame between dots shares them between its sides', () async {
    final line = ink()..strokeWidth = 1;
    final path = Path()..addRect(const Rect.fromLTRB(1.25, -4, 3.75, 4));
    final seen = await _alphas((canvas) {
      final frame = straightFrame(path, line)!;
      expect(fillSharp(canvas, frame.outer, line, hole: frame.inner), isTrue);
    }, 6);
    expect(seen, [64, 191, 0, 191, 64, 0]);
  });

  test('a shape without soft edges covers a dot by its middle', () async {
    final hard = ink()..isAntiAlias = false;
    final seen = await _alphas((canvas) {
      expect(
        fillSharp(canvas, const Rect.fromLTRB(1.4, 0, 3.4, 1), hard),
        isTrue,
      );
    }, 5);
    expect(seen, [0, 255, 255, 0, 0]);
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
    expect(straightLines(bent, ink()..strokeWidth = 1), isNull);
  });

  test('a half ticked box shows a dash', () async {
    Future<Set<int>> white(int row, {bool half = true}) async {
      final box = Box('input', {
        'type': 'checkbox',
        if (half) 'half': true else 'checked': true,
      }, CssStyle(const {'appearance': 'auto'}))..size = const Size(32, 32);
      final recorder = PictureRecorder();
      NativePainter(
        Canvas(recorder),
        box,
        const Rect.fromLTWH(0, 0, 32, 32),
      ).paint(Control.tick);
      final image = await recorder.endRecording().toImage(32, 32);
      final data = (await image.toByteData())!;
      return {
        for (var x = 0; x < 32; x++)
          if (data.getUint8((row * 32 + x) * 4) > 250) x,
      };
    }

    expect(await white(16), {for (var x = 6; x < 26; x++) x});
    expect(await white(10), isEmpty);
    expect(await white(10, half: false), isNotEmpty);
  });

  test('a gradient shares the dots at the edges of its box', () async {
    const rect = Rect.fromLTRB(1.25, 0, 4.5, 1);
    const ends = [Color(0xff000000), Color(0xff000000)];
    final paint = Paint()
      ..shader = Gradient.linear(rect.topLeft, rect.topRight, ends);
    final seen = await _alphas((canvas) {
      expect(fillSharp(canvas, rect, paint), isTrue);
    }, 6);
    expect(seen, [0, 191, 255, 255, 128, 0]);
  });

  test('a stroke under one dot fades instead of growing', () {
    final canvas = Canvas(PictureRecorder())..scale(2);
    final line = ink()..strokeWidth = 0.25;
    expect(thinned(canvas, line), isTrue);
    expect(line.strokeWidth, 0.5);
    expect(line.color.a, closeTo(0.5, 1e-3));
    line.strokeWidth = 0.75;
    expect(thinned(canvas, line), isFalse);
    expect(line.strokeWidth, 0.75);
  });

  test('straight lines enclose nothing', () {
    final path = Path()
      ..moveTo(0, 0)
      ..lineTo(9, 4)
      ..moveTo(0, 5)
      ..lineTo(9, 5);
    expect(lineOnly(path), isTrue);
    expect(lineOnly(path..lineTo(9, 9)), isFalse);
  });

  test('a shallow bow is no line', () {
    final bow = Path()
      ..addArc(Rect.fromCircle(center: Offset.zero, radius: 36), 0.1, 0.3);
    expect(lineOnly(bow), isFalse);
    expect(leaningLines(bow, ink()..strokeWidth = 12), isNull);
  });
}
