import 'dart:math' as math;

import 'package:flutter/painting.dart';
import 'package:vector_math/vector_math_64.dart' show Matrix4;

import 'css_box.dart';
import 'css_svg_clip.dart';
import 'css_svg_shape.dart';
import 'css_value.dart';

Path? clipPath(Box box, Rect whole) {
  final shape = clipNamed(box) == null
      ? shapedClip(box, (name) => _areaOf(box, whole, name))
      : namedClip(box, whole)?.path;
  if (!box.style.cut) return shape;
  final edges = box.style.list('clip');
  double edge(int index, double usual) =>
      edges[index] == null ? usual : number(edges[index]);
  final cut = Path()
    ..addRect(
      Rect.fromLTRB(
        edge(3, 0),
        edge(0, 0),
        math.max(edge(3, 0), edge(1, whole.width)),
        math.max(edge(0, 0), edge(2, whole.height)),
      ).shift(whole.topLeft),
    );
  return shape == null
      ? cut
      : Path.combine(PathOperation.intersect, shape, cut);
}

SvgOutline? namedClip(Box box, Rect whole) {
  final zoom = box.style.zoom;
  final area = Offset.zero & whole.size / zoom;
  final found = clipOutline(box, area, area);
  if (found == null) return null;
  final place = Matrix4.translationValues(whole.left, whole.top, 0)
    ..scaleByDouble(zoom, zoom, 1, 1);
  return (path: found.path.transform(place.storage), worded: found.worded);
}

Rect _areaOf(Box box, Rect whole, Object? name) => switch (name) {
  'padding-box' => box.border.deflateRect(whole),
  'content-box' || 'fill-box' => (box.border + box.padding).deflateRect(whole),
  'margin-box' => _margins(box).inflateRect(whole),
  _ => whole,
};

SvgOutline? drawnClip(Box shape, Rect bounds, Rect view) {
  if (clipNamed(shape) != null) return clipOutline(shape, bounds, view);
  final wide = strokes(shape) ? strokeOf(shape, view.size) / 2 : 0.0;
  final path = shapedClip(
    shape,
    (name) => switch (name) {
      'fill-box' || 'content-box' || 'padding-box' => bounds,
      'view-box' => view,
      _ => bounds.inflate(wide),
    },
  );
  return path == null ? null : (path: path, worded: false);
}

Path? shapedClip(Box box, Rect Function(Object? name) area) {
  final style = box.style;
  final (list, rect) = switch (style.clip) {
    ['in', final name, final List<Object?> shape] => (shape, area(name)),
    final list => (list, area('border-box')),
  };
  final size = rect.size;
  switch (list) {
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
    case ['path', _, final rule, final num zoom]:
      final scale = Matrix4.diagonal3Values(
        zoom.toDouble(),
        zoom.toDouble(),
        1,
      );
      return style.outline.transform(scale.storage).shift(rect.topLeft)
        ..fillType = _fillOf(rule);
    default:
      return null;
  }
}

PathFillType _fillOf(Object? rule) =>
    rule == 'evenodd' ? PathFillType.evenOdd : PathFillType.nonZero;

EdgeInsets _margins(Box box) {
  final wide = box.parent?.contentRect.width ?? 0;
  double side(String name) => resolve(box.style.layout['margin-$name'], wide);
  return EdgeInsets.fromLTRB(
    side('left'),
    side('top'),
    side('right'),
    side('bottom'),
  );
}
