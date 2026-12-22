import 'dart:math' as math;

import 'package:flutter/painting.dart';

import 'css_border.dart';
import 'css_box.dart';
import 'css_filter.dart';
import 'css_shaders.dart';
import 'css_style.dart';
import 'css_value.dart';

void drawOuterShadows(Canvas canvas, CssStyle style, RRect shape) {
  final list = [
    for (final raw in style.list('box-shadow').reversed)
      if (raw case [num x, num y, num blur, num spread, final colour, false])
        (Offset(x.toDouble(), y.toDouble()), blur, spread, colourOf(colour)),
  ];
  if (list.isEmpty) return;
  final solid = (style.background?.a ?? 0) == 1;
  if (!solid) {
    var reach = shape.outerRect;
    for (final (offset, blur, spread, _) in list) {
      final far = shape.outerRect.shift(offset);
      reach = reach.expandToInclude(far.inflate(blurOf(blur) * 2 + spread));
    }
    canvas
      ..save()
      ..clipPath(
        Path()
          ..fillType = PathFillType.evenOdd
          ..addRect(reach.inflate(1))
          ..addRRect(shape),
      );
  }
  for (final (offset, blur, spread, colour) in list) {
    if (colour == null || colour.a == 0) continue;
    final moved = shape.shift(offset);
    final far = spread == 0 ? moved : _spread(moved, spread.toDouble());
    if (far.width <= 0 || far.height <= 0) continue;
    final paint = Paint()..color = colour;
    if (blur <= 0) {
      canvas.drawRRect(far, paint);
      continue;
    }
    canvas.drawRect(
      far.outerRect.inflate(blurOf(blur) * 1.6),
      Paint()..shader = CssShaders.shadow(far, sigma(blur), colour),
    );
  }
  if (!solid) canvas.restore();
}

void drawInsetShadows(Canvas canvas, Box box, RRect shape) {
  final inner = insetShape(shape, box.border);
  for (final raw in box.style.list('box-shadow').reversed) {
    if (raw case [num x, num y, num blur, num spread, final colour, true]) {
      final offset = Offset(x.toDouble(), y.toDouble());
      final hole = _spread(inner.shift(offset), -spread.toDouble());
      final paint = Paint()
        ..color = colourOf(colour) ?? const Color(0x00000000);
      canvas
        ..save()
        ..clipRRect(inner);
      if (hole.width <= 0 || hole.height <= 0) {
        canvas.drawRect(inner.outerRect, paint);
      } else if (blur > 0) {
        final around = inner.outerRect.inflate(
          blurOf(blur) + math.max(0, -spread),
        );
        final shader = CssShaders.shadow(
          hole,
          sigma(blur),
          paint.color,
          around: around.expandToInclude(around.shift(offset)),
        );
        canvas.drawRect(inner.outerRect, Paint()..shader = shader);
      } else {
        canvas.drawDRRect(
          RRect.fromRectAndRadius(
            inner.outerRect.expandToInclude(hole.outerRect).inflate(1),
            Radius.zero,
          ),
          hole,
          paint,
        );
      }
      canvas.restore();
    }
  }
}

RRect _spread(RRect shape, double by) {
  Radius grown(Radius radius) => radius == Radius.zero
      ? radius
      : Radius.elliptical(
          math.max(0, radius.x + by),
          math.max(0, radius.y + by),
        );
  return RRect.fromRectAndCorners(
    shape.outerRect.inflate(by),
    topLeft: grown(shape.tlRadius),
    topRight: grown(shape.trRadius),
    bottomRight: grown(shape.brRadius),
    bottomLeft: grown(shape.blRadius),
  );
}
