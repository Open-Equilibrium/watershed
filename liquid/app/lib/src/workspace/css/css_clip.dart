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
            _ => resolve(value, basis),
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
      final least = round && x is String ? math.min(across, down) : across;
      return Path()..addOval(
        Rect.fromCenter(
          center: rect.topLeft + at,
          width: least * 2,
          height: (round ? least : down) * 2,
        ),
      );
    case ['inset', final top, final right, final bottom, final left, final r]:
      return Path()..addRRect(
        RRect.fromRectAndRadius(
          Rect.fromLTRB(
            rect.left + resolve(left, size.width),
            rect.top + resolve(top, size.height),
            rect.right - resolve(right, size.width),
            rect.bottom - resolve(bottom, size.height),
          ),
          Radius.circular(resolve(r, size.width)),
        ),
      );
    case ['polygon', final List<Object?> points]:
      return Path()..addPolygon([
        for (final point in points) rect.topLeft + positionOf(point, size),
      ], true);
    case ['path', _]:
      return style.outline.shift(rect.topLeft);
    default:
      return null;
  }
}
