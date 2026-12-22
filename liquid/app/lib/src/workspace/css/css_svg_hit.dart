import 'dart:math' as math;

import 'package:flutter/painting.dart';
import 'package:vector_math/vector_math_64.dart' show Matrix4;

import 'css_box.dart';
import 'css_svg_shape.dart';

Box? hitSvg(Box svg, Offset at, Rect rect) {
  final inverse = Matrix4.tryInvert(svgMatrix(svg, rect));
  if (inverse == null) return null;
  return _hit(
    svg.children,
    MatrixUtils.transformPoint(inverse, at),
    viewOf(svg),
  );
}

Box? _hit(List<Box> shapes, Offset at, Rect view) {
  for (final box in shapes.reversed) {
    if (undrawnShapes.contains(box.tag) || !box.style.touchable) continue;
    var local = at;
    if (shapeMatrix(box, view) case final matrix?) {
      final inverse = Matrix4.tryInvert(matrix);
      if (inverse == null) continue;
      local = MatrixUtils.transformPoint(inverse, at);
    }
    if (box.children.isNotEmpty) {
      if (_hit(box.children, local, view) case final found?) return found;
    }
    if (box.tag == 'text') {
      final held = box.shapeCache;
      if (held is Rect && held.contains(local)) return box;
      continue;
    }
    if (const {'g', '#text'}.contains(box.tag)) continue;
    final path = pathOf(box, view.size);
    if (fills(box) && path.contains(local)) return box;
    final reach = math.max(3, strokeOf(box, view.size) / 2 + 1);
    if (strokes(box) &&
        path.getBounds().inflate(reach.toDouble()).contains(local)) {
      for (final metric in path.computeMetrics()) {
        final step = math.max(reach, metric.length / 1000);
        for (var d = 0.0; d <= metric.length; d += step) {
          final point = metric.getTangentForOffset(d)?.position;
          if (point != null && (point - local).distance <= reach) return box;
        }
      }
    }
  }
  return null;
}
