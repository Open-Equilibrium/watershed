import 'dart:math' as math;

import 'package:flutter/painting.dart';

import 'css_box.dart';
import 'css_ink.dart';
import 'css_value.dart';

void drawLine(
  Canvas canvas,
  AppInk ink,
  Path path,
  Color colour,
  double width,
  String line,
) {
  final paint = Paint()
    ..color = colour
    ..style = PaintingStyle.stroke
    ..strokeWidth = width;
  switch (line) {
    case 'dashed':
      canvas.drawPath(ink.dashed(path, [width * 3, width * 2]), paint);
    case 'dotted':
      paint.strokeCap = StrokeCap.round;
      canvas.drawPath(ink.dashed(path, [0.01, width * 2]), paint);
    case 'double':
      final third = width / 3;
      canvas.drawPath(path, paint);
      canvas.drawPath(
        path,
        Paint()
          ..blendMode = BlendMode.clear
          ..style = PaintingStyle.stroke
          ..strokeWidth = third,
      );
    default:
      canvas.drawPath(path, paint);
  }
}

void decorateText(
  Canvas canvas,
  AppInk ink,
  Offset at,
  Box box,
  TextPainter painter, {
  required bool over,
}) {
  var from = 0;
  for (final piece in box.pieces!) {
    final start = from;
    from += piece.text.length;
    var lined = piece.box ?? box.parent!;
    bool plain(Box box) =>
        box.style.str('text-decoration-line', 'none') == 'none';
    while (plain(lined) && !identical(lined, box.parent)) {
      lined = lined.parent!;
    }
    final style = lined.style;
    final lines = style.str('text-decoration-line', 'none').split(' ');
    if (piece.atomic || lines.contains('line-through') != over) continue;
    if (!over && lines.first == 'none') continue;
    final size = style.fontSize;
    final width = style.map['text-decoration-thickness'] is num
        ? style.n('text-decoration-thickness')
        : math.max(1.0, size / 16);
    final gap = style.map['text-underline-offset'] is num
        ? style.n('text-underline-offset')
        : size * 0.1;
    final colour = colourOf(style.map['text-decoration-color']) ?? style.colour;
    final places = painter.getBoxesForSelection(
      TextSelection(baseOffset: start, extentOffset: from),
    );
    for (final place in places) {
      final base = place.bottom - (place.bottom - place.top - size) / 2;
      final heights = [
        if (lines.contains('underline')) base - size * 0.16 + gap + width / 2,
        if (lines.contains('overline')) base - size,
        if (over) base - size * 0.44,
      ];
      for (final height in heights) {
        final line = style.str('text-decoration-style');
        final path = Path()..moveTo(place.left, height);
        if (line == 'wavy') {
          final step = math.max(1.0, width * 2);
          var up = true;
          for (var x = place.left; x < place.right; x += step) {
            path.relativeQuadraticBezierTo(
              step / 2,
              up ? -step : step,
              step,
              0,
            );
            up = !up;
          }
        } else {
          path.lineTo(place.right, height);
        }
        if (line == 'double') {
          final paint = Paint()
            ..color = colour
            ..style = PaintingStyle.stroke
            ..strokeWidth = width;
          canvas
            ..drawPath(path.shift(at), paint)
            ..drawPath(path.shift(at + Offset(0, width * 2)), paint);
        } else {
          drawLine(canvas, ink, path.shift(at), colour, width, line);
        }
      }
    }
  }
}
