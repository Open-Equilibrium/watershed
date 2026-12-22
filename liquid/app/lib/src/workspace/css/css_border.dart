import 'dart:math' as math;

import 'package:flutter/painting.dart';

import 'css_box.dart';
import 'css_control.dart';
import 'css_edge.dart';
import 'css_ink.dart';
import 'css_line.dart';
import 'css_space.dart';
import 'css_style.dart';
import 'css_value.dart';

bool outlined(CssStyle style) =>
    style.str('outline-style', 'none') != 'none' &&
    style.n('outline-width', 3 * style.zoom) > 0;

void drawBorders(
  Canvas canvas,
  AppInk ink,
  CssStyle style,
  RRect shape, {
  double over = 0,
}) => _drawFrame(
  canvas,
  ink,
  shape,
  style.borderWidths,
  style.borderColours,
  style.borderStyles,
  over: over,
);

void _drawFrame(
  Canvas canvas,
  AppInk ink,
  RRect shape,
  List<double> widths,
  List<Color> colours,
  List<String> lines, {
  (RRect, RRect)? whole,
  double over = 0,
}) {
  if (lines.any(_deep.contains)) {
    return _drawDeep(canvas, ink, shape, widths, colours, lines);
  }
  final insets = EdgeInsets.fromLTRB(
    widths[0],
    widths[1],
    widths[2],
    widths[3],
  );
  final inner = insetShape(shape, insets);
  final alike = colours.toSet().length == 1 && lines.toSet().length == 1;
  final rounded = !_square(shape);
  final shut =
      shape.width <= insets.horizontal || shape.height <= insets.vertical;
  if (rounded && shut && whole == null && lines.any(_broken.contains)) {
    canvas
      ..save()
      ..clipRRect(shape.inflate(over));
    final plain = RRect.fromRectAndRadius(shape.outerRect, Radius.zero);
    _drawFrame(canvas, ink, plain, widths, colours, lines);
    canvas.restore();
    return;
  }
  if (alike) {
    if (colours.first.a == 0) return;
    switch (lines.first) {
      case 'solid':
        canvas.drawDRRect(
          shape.inflate(over),
          inner,
          Paint()..color = colours.first,
        );
        return;
      case 'double':
        _double(canvas, shape, insets, colours.first);
        return;
      case 'dotted' || 'dashed'
          when rounded && widths.toSet().length == 1 && widths.first > 0:
        final width = widths.first;
        _stroked(canvas, ink, shape, insets, width, colours, lines, 0, over);
        return;
    }
  }
  final outer = shape.outerRect;
  final (full, middle) = whole ?? (shape, inner);
  const edges = [(3, 0), (0, 1), (1, 2), (2, 3)];
  const joined = {'solid', 'double'};
  final done = <int>{};
  for (final side in const [1, 3, 0, 2]) {
    final (width, colour, line) = (widths[side], colours[side], lines[side]);
    if (width <= 0 || colour.a == 0 || done.contains(side)) continue;
    if (!alike || rounded) {
      final part = Path();
      final group = [
        side,
        if (joined.contains(line))
          for (var other = 0; other < 4; other++)
            if (other != side &&
                !done.contains(other) &&
                colours[other] == colour &&
                lines[other] == line)
              other,
      ];
      done.addAll(group);
      final radii = [
        inner.tlRadius,
        inner.trRadius,
        inner.brRadius,
        inner.blRadius,
      ];
      final arced =
          rounded &&
          (whole != null ||
              line == 'double' ||
              radii[edges[side].$1] != Radius.zero ||
              radii[edges[side].$2] != Radius.zero);
      bool covered(int corner) =>
          !arced &&
          edges.indexed.any(
            (edge) =>
                (edge.$2.$1 == corner || edge.$2.$2 == corner) &&
                !done.contains(edge.$1) &&
                lines[edge.$1] == 'solid' &&
                widths[edge.$1] > 0 &&
                colours[edge.$1].a == 1,
          );
      for (final other in group) {
        final (from, to) = edges[other];
        part.addPolygon(
          _mitre(full, middle, from, to, (covered(from), covered(to))),
          true,
        );
      }
      canvas
        ..save()
        ..clipPath(part);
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

List<Offset> _mitre(
  RRect shape,
  RRect inner,
  int from,
  int to,
  (bool, bool) square,
) {
  final radii = [
    shape.tlRadius,
    shape.trRadius,
    shape.brRadius,
    shape.blRadius,
  ];
  List<Offset> cornersOf(Rect rect) => [
    rect.topLeft,
    rect.topRight,
    rect.bottomRight,
    rect.bottomLeft,
  ];
  final corners = cornersOf(shape.outerRect);
  final within = cornersOf(inner.outerRect);
  Offset reach(int corner) {
    final by = within[corner] - corners[corner];
    double times(double radius, double width) =>
        width == 0 ? 1 : math.max(1, radius / width.abs());
    final wanted = math.max(
      times(radii[corner].x, by.dx),
      times(radii[corner].y, by.dy),
    );
    final (width, room) = corners[from].dy == corners[to].dy
        ? (by.dy.abs(), inner.height)
        : (by.dx.abs(), inner.width);
    return by * (width == 0 ? wanted : math.min(wanted, 1 + room / width));
  }

  final (a, b, u, v) = (corners[from], corners[to], reach(from), reach(to));
  final cross = u.dx * v.dy - u.dy * v.dx;
  if (cross.abs() > 1e-6) {
    final by = b - a;
    final near = (by.dx * v.dy - by.dy * v.dx) / cross;
    final far = (by.dx * u.dy - by.dy * u.dx) / cross;
    if (near > 0 && near < 1 && far > 0 && far < 1) return [a, b, a + u * near];
  }
  Offset inwards(Offset by, {required bool square}) => !square
      ? by
      : a.dy == b.dy
      ? Offset(0, by.dy)
      : Offset(by.dx, 0);
  return [
    a,
    b,
    b + inwards(v, square: square.$2),
    a + inwards(u, square: square.$1),
  ];
}

const _deep = {'inset', 'outset', 'groove', 'ridge'};

void _drawDeep(
  Canvas canvas,
  AppInk ink,
  RRect shape,
  List<double> widths,
  List<Color> colours,
  List<String> lines,
) {
  const twofold = {'groove', 'ridge'};
  List<Color> shaded({required bool outer}) => [
    for (final (side, colour) in colours.indexed)
      switch (lines[side]) {
        'inset' => sunken(colour, side, inwards: true),
        'outset' => sunken(colour, side, inwards: false),
        'groove' => sunken(colour, side, inwards: outer),
        'ridge' => sunken(colour, side, inwards: !outer),
        _ => colour,
      },
  ];
  final flat = [
    for (final line in lines) _deep.contains(line) ? 'solid' : line,
  ];
  if (!lines.any(twofold.contains)) {
    _drawFrame(canvas, ink, shape, widths, shaded(outer: true), flat);
    return;
  }
  final half = [
    for (final (side, width) in widths.indexed)
      flat[side] == 'solid' ? (width / 2).ceilToDouble() : width,
  ];
  final rest = [for (final (side, width) in widths.indexed) width - half[side]];
  final whole = (
    shape,
    insetShape(
      shape,
      EdgeInsets.fromLTRB(widths[0], widths[1], widths[2], widths[3]),
    ),
  );
  final above = shaded(outer: true);
  _drawFrame(canvas, ink, shape, half, above, flat, whole: whole);
  final inner = insetShape(
    shape,
    EdgeInsets.fromLTRB(half[0], half[1], half[2], half[3]),
  );
  final below = shaded(outer: false);
  _drawFrame(canvas, ink, inner, rest, below, flat, whole: whole);
}

const _broken = {'dotted', 'dashed'};

void _stroked(
  Canvas canvas,
  AppInk ink,
  RRect shape,
  EdgeInsets insets,
  double width,
  List<Color> colours,
  List<String> lines,
  int side, [
  double over = 0,
]) {
  final widths = [
    for (final each in [insets.left, insets.top, insets.right, insets.bottom])
      each.round(),
  ];
  final clipped =
      over > 0 || widths.toSet().length > 1 || widths.any((each) => each.isOdd);
  if (clipped) {
    canvas
      ..save()
      ..clipPath(
        Path()
          ..fillType = PathFillType.evenOdd
          ..addRRect(shape.inflate(over))
          ..addRRect(insetShape(shape, insets)),
      );
  }
  strokePath(
    canvas,
    ink,
    roundPath(insetShape(shape, insets ~/ 2)),
    colours[side],
    width,
    lines[side],
    closed: true,
    drawn:
        math.max(
          width,
          math.max(widths[(side + 1) % 4], widths[(side + 3) % 4]).toDouble(),
        ) *
        (clipped && !(lines[side] == 'dotted' && width > 3) ? 2 : 1),
  );
  if (clipped) canvas.restore();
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

Path roundPath(RRect shape) => Path()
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

RRect innerShape(Box box, Offset at) {
  final (style, shared) = (box.style, box.grid?.collapsed ?? false);
  final [left, top, right, bottom] = style.borderWidths;
  return insetShape(
    style.shape(snapped(at & box.size, seatOf(box) - at)),
    !shared
        ? box.border
        : style.rounded
        ? EdgeInsets.fromLTRB(left, top, right, bottom)
        : EdgeInsets.zero,
  );
}

RRect clipShape(Box box, Offset at) {
  final style = box.style;
  final shape = innerShape(box, at);
  if (style.clipsX && style.clipsY) return shape;
  final inner = shape.outerRect;
  const far = 1e5;
  return RRect.fromRectAndRadius(
    Rect.fromLTRB(
      style.clipsX ? inner.left : at.dx - far,
      style.clipsY ? inner.top : at.dy - far,
      style.clipsX ? inner.right : at.dx + far,
      style.clipsY ? inner.bottom : at.dy + far,
    ),
    Radius.zero,
  );
}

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

void _drawRing(Canvas canvas, Box box, Rect rect, Color colour) {
  final style = box.style;
  final control = controlOf(box);
  final native = isNative(style) && control != Control.range;
  final zoom = style.zoom;
  final by = style.n('outline-offset') + (style.bordered ? 0 : zoom);
  final outer = switch (box.props['type']) {
    'radio' when native => RRect.fromRectAndRadius(
      rect.inflate(by),
      Radius.circular(rect.shortestSide),
    ).scaleRadii(),
    _ when style.rounded => outsetShape(style.shape(rect), by),
    _ => RRect.fromRectAndRadius(
      rect.inflate(by),
      Radius.circular((native && control != Control.menu ? 3 : 4) * zoom),
    ),
  };
  canvas.drawDRRect(
    outer,
    insetShape(outer, EdgeInsets.all(2 * zoom)),
    Paint()..color = colour,
  );
}

void drawOutline(Canvas canvas, AppInk ink, Box box, Rect rect) {
  final style = box.style;
  final shape = style.shape(rect);
  final width = style.n('outline-width', 3 * style.zoom);
  final grown = outsetShape(shape, style.n('outline-offset') + width);
  final colour = colourOf(style.map['outline-color']) ?? style.colour;
  final kind = style.str('outline-style');
  if (kind == 'auto') return _drawRing(canvas, box, rect, colour);
  _drawFrame(
    canvas,
    ink,
    grown,
    List.filled(4, width),
    List.filled(4, colour),
    List.filled(4, kind),
  );
}
