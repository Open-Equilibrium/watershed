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

void drawBorders(Canvas canvas, AppInk ink, CssStyle style, RRect shape) {
  final widths = style.borderWidths;
  final colours = style.borderColours;
  final lines = style.borderStyles;
  final insets = EdgeInsets.fromLTRB(
    widths[0],
    widths[1],
    widths[2],
    widths[3],
  );
  final inner = insetShape(shape, insets);
  final even =
      widths.toSet().length == 1 &&
      colours.toSet().length == 1 &&
      lines.toSet().length == 1;
  if (even) {
    if (lines.first == 'solid') {
      if (colours.first.a > 0) {
        canvas.drawDRRect(shape, inner, Paint()..color = colours.first);
      }
    } else {
      final middle = insetShape(shape, insets / 2);
      drawLine(
        canvas,
        ink,
        Path()..addRRect(middle),
        colours.first,
        widths.first,
        lines.first,
      );
    }
    return;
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
    if (widths[side] <= 0 || colours[side].a == 0) continue;
    final (from, to) = edges[side];
    canvas
      ..save()
      ..clipPath(
        Path()..addPolygon([
          corners[from],
          corners[to],
          within[to],
          within[from],
        ], true),
        doAntiAlias: style.rounded,
      );
    if (lines[side] == 'solid') {
      canvas.drawDRRect(shape, inner, Paint()..color = colours[side]);
    } else {
      final middle = insetShape(shape, insets / 2);
      drawLine(
        canvas,
        ink,
        Path()..addRRect(middle),
        colours[side],
        widths[side],
        lines[side],
      );
    }
    canvas.restore();
  }
}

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

void drawOutline(Canvas canvas, AppInk ink, CssStyle style, RRect shape) {
  final width = style.n('outline-width', 3);
  final grown = shape.inflate(style.n('outline-offset') + width / 2);
  final colour = colourOf(style.map['outline-color']) ?? style.colour;
  drawLine(
    canvas,
    ink,
    Path()..addRRect(grown),
    colour,
    width,
    style.str('outline-style'),
  );
}
