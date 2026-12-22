import 'dart:math' as math;

import 'package:flutter/painting.dart';
import 'package:vector_math/vector_math_64.dart' show Matrix4;

import 'css_box.dart';
import 'css_clip.dart';
import 'css_svg_place.dart';
import 'css_svg_shape.dart';
import 'css_svg_text.dart';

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
    if (box.style.clip.isNotEmpty) {
      final bounds = boundsOf(box, view) ?? Rect.zero;
      final cut = drawnClip(box, bounds, view);
      if (cut != null && !cut.worded && !cut.path.contains(local)) continue;
    }
    if (box.tag == 'svg') {
      final inner = innerView(box, view);
      if (box.clips && !inner.port.contains(local)) continue;
      final back = Matrix4.tryInvert(inner.matrix);
      if (back == null) continue;
      final at = MatrixUtils.transformPoint(back, local);
      if (_hit(box.children, at, inner.view) case final found?) return found;
      continue;
    }
    if (const {'g', 'use'}.contains(box.tag)) {
      if (_hit(box.children, local, view) case final found?) return found;
      continue;
    }
    if (box.tag == 'text') {
      final held = box.shapeCache;
      final found = held is SvgText ? held.reached(local) : null;
      if (found != null) return found;
      continue;
    }
    if (!outlinedShapes.contains(box.tag)) continue;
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
