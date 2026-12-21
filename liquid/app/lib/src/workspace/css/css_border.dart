import 'dart:math' as math;

import 'package:flutter/painting.dart';

import 'css_box.dart';
import 'css_ink.dart';
import 'css_line.dart';
import 'css_style.dart';
import 'css_value.dart';

bool outlined(CssStyle style) =>
    style.str('outline-style', 'none') != 'none' &&
    style.n('outline-width', 3) > 0;

void drawBorders(Canvas canvas, AppInk ink, CssStyle style, RRect shape) =>
    _drawFrame(
      canvas,
      ink,
      shape,
      style.borderWidths,
      style.borderColours,
      style.borderStyles,
    );

void _drawFrame(
  Canvas canvas,
  AppInk ink,
  RRect shape,
  List<double> widths,
  List<Color> colours,
  List<String> lines,
) {
  final insets = EdgeInsets.fromLTRB(
    widths[0],
    widths[1],
    widths[2],
    widths[3],
  );
  final inner = insetShape(shape, insets);
  final alike = colours.toSet().length == 1 && lines.toSet().length == 1;
  final rounded = !_square(shape);
  if (alike) {
    if (colours.first.a == 0) return;
    switch (lines.first) {
      case 'solid':
        canvas.drawDRRect(shape, inner, Paint()..color = colours.first);
        return;
      case 'double':
        _double(canvas, shape, insets, colours.first);
        return;
      case 'dotted' || 'dashed'
          when rounded && widths.toSet().length == 1 && widths.first > 0:
        _stroked(canvas, ink, shape, insets, widths.first, colours, lines, 0);
        return;
    }
  }
  final (outer, hole) = (shape.outerRect, inner.outerRect);
  final corners = [
    outer.topLeft,
    outer.topRight,
    outer.bottomRight,
    outer.bottomLeft,
  ];
  final within = [
    hole.topLeft,
    hole.topRight,
    hole.bottomRight,
    hole.bottomLeft,
  ];
  const edges = [(3, 0), (0, 1), (1, 2), (2, 3)];
  for (var side = 0; side < 4; side++) {
    final (width, colour, line) = (widths[side], colours[side], lines[side]);
    if (width <= 0 || colour.a == 0) continue;
    final (from, to) = edges[side];
    if (!alike || rounded) {
      canvas
        ..save()
        ..clipPath(
          Path()..addPolygon([
            corners[from],
            corners[to],
            within[to],
            within[from],
          ], true),
          doAntiAlias: rounded,
        );
    }
    switch (line) {
      case 'solid':
        canvas.drawDRRect(shape, inner, Paint()..color = colour);
      case 'double':
        _double(canvas, shape, insets, colour);
      case _ when rounded:
        _stroked(canvas, ink, shape, insets, width, colours, lines, side);
      default:
        final half = width / 2;
        final (a, b) = switch (side) {
          0 => (outer.topLeft, outer.bottomLeft),
          1 => (outer.topLeft, outer.topRight),
          2 => (outer.topRight, outer.bottomRight),
          _ => (outer.bottomLeft, outer.bottomRight),
        };
        final by = switch (side) {
          0 => Offset(half, 0),
          1 => Offset(0, half),
          2 => Offset(-half, 0),
          _ => Offset(0, -half),
        };
        strokeLine(canvas, ink, a + by, b + by, colour, width, line);
    }
    if (!alike || rounded) canvas.restore();
  }
}

void _stroked(
  Canvas canvas,
  AppInk ink,
  RRect shape,
  EdgeInsets insets,
  double width,
  List<Color> colours,
  List<String> lines,
  int side,
) {
  final middle = _outline(insetShape(shape, insets / 2));
  strokePath(
    canvas,
    ink,
    middle,
    colours[side],
    width,
    lines[side],
    closed: true,
  );
}

void _double(Canvas canvas, RRect shape, EdgeInsets insets, Color colour) {
  double third(double width) => ((width + 1) / 3).floorToDouble();
  final part = EdgeInsets.fromLTRB(
    third(insets.left),
    third(insets.top),
    third(insets.right),
    third(insets.bottom),
  );
  final paint = Paint()..color = colour;
  canvas
    ..drawDRRect(shape, insetShape(shape, part), paint)
    ..drawDRRect(
      insetShape(shape, insets - part),
      insetShape(shape, insets),
      paint,
    );
}

bool _square(RRect shape) =>
    shape.tlRadius == Radius.zero &&
    shape.trRadius == Radius.zero &&
    shape.brRadius == Radius.zero &&
    shape.blRadius == Radius.zero;

Path _outline(RRect shape) => Path()
  ..moveTo(shape.left + shape.tlRadiusX, shape.top)
  ..lineTo(shape.right - shape.trRadiusX, shape.top)
  ..arcToPoint(
    Offset(shape.right, shape.top + shape.trRadiusY),
    radius: shape.trRadius,
  )
  ..lineTo(shape.right, shape.bottom - shape.brRadiusY)
  ..arcToPoint(
    Offset(shape.right - shape.brRadiusX, shape.bottom),
    radius: shape.brRadius,
  )
  ..lineTo(shape.left + shape.blRadiusX, shape.bottom)
  ..arcToPoint(
    Offset(shape.left, shape.bottom - shape.blRadiusY),
    radius: shape.blRadius,
  )
  ..lineTo(shape.left, shape.top + shape.tlRadiusY)
  ..arcToPoint(
    Offset(shape.left + shape.tlRadiusX, shape.top),
    radius: shape.tlRadius,
  )
  ..close();

RRect insetShape(RRect shape, EdgeInsets by) {
  Radius less(Radius radius, double x, double y) =>
      Radius.elliptical(math.max(0, radius.x - x), math.max(0, radius.y - y));
  return RRect.fromRectAndCorners(
    by.deflateRect(shape.outerRect),
    topLeft: less(shape.tlRadius, by.left, by.top),
    topRight: less(shape.trRadius, by.right, by.top),
    bottomRight: less(shape.brRadius, by.right, by.bottom),
    bottomLeft: less(shape.blRadius, by.left, by.bottom),
  );
}

RRect innerShape(Box box, Offset at) =>
    insetShape(box.style.shape(at & box.size), box.border);

RRect outsetShape(RRect shape, double by) {
  Radius more(Radius radius) {
    double grown(double one) {
      if (one <= 0) return 0;
      final short = math.min(one / by, 1) - 1;
      return one + by * (1 + short * short * short);
    }

    return by <= 0
        ? Radius.elliptical(
            math.max(0, radius.x + by),
            math.max(0, radius.y + by),
          )
        : Radius.elliptical(grown(radius.x), grown(radius.y));
  }

  return RRect.fromRectAndCorners(
    shape.outerRect.inflate(by),
    topLeft: more(shape.tlRadius),
    topRight: more(shape.trRadius),
    bottomRight: more(shape.brRadius),
    bottomLeft: more(shape.blRadius),
  );
}

void drawOutline(Canvas canvas, AppInk ink, CssStyle style, RRect shape) {
  final width = style.n('outline-width', 3);
  final grown = outsetShape(shape, style.n('outline-offset') + width);
  final colour = colourOf(style.map['outline-color']) ?? style.colour;
  final kind = style.str('outline-style');
  _drawFrame(
    canvas,
    ink,
    grown,
    List.filled(4, width),
    List.filled(4, colour),
    List.filled(4, kind == 'auto' ? 'solid' : kind),
  );
}
