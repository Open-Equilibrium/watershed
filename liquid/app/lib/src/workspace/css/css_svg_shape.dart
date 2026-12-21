import 'dart:math' as math;

import 'package:flutter/painting.dart';
import 'package:vector_math/vector_math_64.dart' show Matrix4;

import 'css_box.dart';
import 'css_path.dart';
import 'css_transform.dart';
import 'css_value.dart';

Rect? viewBoxOf(Box svg) {
  final parts = numbers('${svg.props['viewBox'] ?? ''}');
  if (parts.length != 4 || parts.any((part) => part.isNaN)) return null;
  return Rect.fromLTWH(parts[0], parts[1], parts[2], parts[3]);
}

Rect viewOf(Box svg) =>
    viewBoxOf(svg) ?? Offset.zero & svg.size / svg.style.zoom;

Matrix4 svgMatrix(Box svg, Rect rect) {
  final view = viewBoxOf(svg);
  final matrix = Matrix4.translationValues(rect.left, rect.top, 0);
  if (view == null || view.isEmpty) {
    return matrix..scaleByDouble(svg.style.zoom, svg.style.zoom, 1, 1);
  }
  var (x, y) = (rect.width / view.width, rect.height / view.height);
  final fit = '${svg.props['preserveAspectRatio'] ?? 'xMidYMid meet'}';
  if (fit != 'none') {
    x = y = fit.contains('slice') ? math.max(x, y) : math.min(x, y);
  }
  final spare = Offset(
    rect.width - view.width * x,
    rect.height - view.height * y,
  );
  double share(String least, String most) =>
      fit == 'none' || fit.contains(least)
      ? 0
      : fit.contains(most)
      ? 1
      : 0.5;
  return matrix
    ..translateByDouble(
      spare.dx * share('xMin', 'xMax'),
      spare.dy * share('YMin', 'YMax'),
      0,
      1,
    )
    ..scaleByDouble(x, y, 1, 1)
    ..translateByDouble(-view.left, -view.top, 0, 1);
}

Matrix4? shapeMatrix(Box box, Rect view) {
  final attribute = box.props['transform'];
  if (attribute == null && !box.style.transformed) return null;
  final matrix = Matrix4.identity();
  if (box.style.transformed) {
    final origin = box.style.map['transform-origin'];
    final at = origin == null
        ? Offset.zero
        : positionOf(origin, view.size) + view.topLeft;
    matrix
      ..translateByDouble(at.dx, at.dy, 0, 1)
      ..multiply(matrixOf(box.style.list('translate'), view.size))
      ..multiply(matrixOf(box.style.list('rotate'), view.size))
      ..multiply(matrixOf(box.style.list('scale'), view.size))
      ..multiply(matrixOf(box.style.list('transform'), view.size))
      ..translateByDouble(-at.dx, -at.dy, 0, 1);
  } else {
    matrix.multiply(attributeMatrix('$attribute'));
  }
  return matrix;
}

const undrawnShapes = {
  'defs',
  'linearGradient',
  'radialGradient',
  'stop',
  'marker',
};

bool strokes(Box box) =>
    box.style.map['stroke'] != null && box.style.map['stroke'] != 'none';

bool fills(Box box) => box.style.map['fill'] != 'none';

Path pathOf(Box box) => ((box.shapeCache ??= _pathOf(box)) as Path)
  ..fillType = box.style.str('fill-rule') == 'evenodd'
      ? PathFillType.evenOdd
      : PathFillType.nonZero;

List<Offset> pointsOf(Box box) {
  final parts = numbers('${box.props['points'] ?? ''}');
  return [
    for (var i = 0; i + 1 < parts.length; i += 2)
      Offset(number(parts[i]), number(parts[i + 1])),
  ];
}

Path _pathOf(Box box) {
  double at(String name) => number(box.props[name]);
  switch (box.tag) {
    case 'path':
      return svgPath('${box.props['d'] ?? ''}');
    case 'rect':
      final rx = number(box.props['rx'], at('ry'));
      return Path()..addRRect(
        RRect.fromRectAndRadius(
          Rect.fromLTWH(at('x'), at('y'), at('width'), at('height')),
          Radius.elliptical(rx, number(box.props['ry'], rx)),
        ),
      );
    case 'circle':
      return Path()..addOval(
        Rect.fromCircle(center: Offset(at('cx'), at('cy')), radius: at('r')),
      );
    case 'ellipse':
      return Path()..addOval(
        Rect.fromCenter(
          center: Offset(at('cx'), at('cy')),
          width: at('rx') * 2,
          height: at('ry') * 2,
        ),
      );
    case 'line':
      return Path()
        ..moveTo(at('x1'), at('y1'))
        ..lineTo(at('x2'), at('y2'));
    case 'polyline' || 'polygon':
      return Path()..addPolygon(pointsOf(box), box.tag == 'polygon');
    default:
      return Path();
  }
}
