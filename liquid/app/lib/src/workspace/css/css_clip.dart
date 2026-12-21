import 'dart:math' as math;

import 'package:flutter/painting.dart';

import 'css_style.dart';
import 'css_value.dart';

Path? clipPath(CssStyle style, Rect rect) {
  final size = rect.size;
  switch (style.clip) {
    case ['ellipse', final x, final y, final cx, final cy, final circle]:
      final at = Offset(resolve(cx, size.width), resolve(cy, size.height));
      double radius(Object? value, double near, double far, double basis) =>
          switch (value) {
            'closest-side' => math.min(near, far),
            'farthest-side' => math.max(near, far),
            _ => resolve(value, basis).abs(),
          };
      final diagonal =
          math.sqrt(size.width * size.width + size.height * size.height) /
          math.sqrt2;
      final round = circle == true;
      final across = radius(
        x,
        at.dx,
        size.width - at.dx,
        round ? diagonal : size.width,
      );
      final down = radius(
        y,
        at.dy,
        size.height - at.dy,
        round ? diagonal : size.height,
      );
      final least = round && x is String
          ? (x == 'farthest-side' ? math.max : math.min)(across, down)
          : across;
      return Path()..addOval(
        Rect.fromCenter(
          center: rect.topLeft + at,
          width: least * 2,
          height: (round ? least : down) * 2,
        ),
      );
    case [
      'inset',
      final top,
      final right,
      final bottom,
      final left,
      final List<Object?> corners,
    ]:
      Radius corner(int index) {
        final [x, y] = corners[index]! as List<Object?>;
        return Radius.elliptical(
          resolve(x, size.width),
          resolve(y, size.height),
        );
      }

      return Path()..addRRect(
        RRect.fromRectAndCorners(
          Rect.fromLTRB(
            rect.left + resolve(left, size.width),
            rect.top + resolve(top, size.height),
            rect.right - resolve(right, size.width),
            rect.bottom - resolve(bottom, size.height),
          ),
          topLeft: corner(0),
          topRight: corner(1),
          bottomRight: corner(2),
          bottomLeft: corner(3),
        ).scaleRadii(),
      );
    case ['polygon', final List<Object?> points, final rule]:
      return Path()
        ..fillType = _fillOf(rule)
        ..addPolygon([
          for (final point in points) rect.topLeft + positionOf(point, size),
        ], true);
    case ['path', _, final rule]:
      return style.outline.shift(rect.topLeft)..fillType = _fillOf(rule);
    default:
      return null;
  }
}

PathFillType _fillOf(Object? rule) =>
    rule == 'evenodd' ? PathFillType.evenOdd : PathFillType.nonZero;
