import 'package:flutter/widgets.dart';

import 'css_box.dart';
import 'css_geometry.dart';
import 'css_kinds.dart';
import 'css_scene.dart';
import 'css_svg_effects.dart';
import 'css_svg_place.dart';
import 'css_svg_shape.dart';
import 'css_svg_text.dart';

Iterable<(Box, SvgSpan)> chartText(Box svg, Scene scene) sync* {
  Iterable<(Box, SvgSpan)> visit(
    Box parent,
    Rect view,
    Matrix4 matrix,
    Rect clip,
  ) sync* {
    for (final child in parent.children) {
      if (undrawn(child) || SvgEffects.on(child)) continue;
      final turn = shapeMatrix(child, view);
      final next = turn == null ? matrix : (matrix.clone()..multiply(turn));
      switch (child.tag) {
        case 'g' || 'use':
          yield* visit(child, view, next, clip);
        case 'svg':
          final inner = innerView(child, view);
          final port = MatrixUtils.transformRect(next, inner.port);
          yield* visit(
            child,
            inner.view,
            next.clone()..multiply(inner.matrix),
            child.clips ? clip.intersect(port) : clip,
          );
        case 'text':
          final label = child.shapeCache;
          final text = label is SvgText
              ? label
              : SvgText(scene.measure.shaper, child, view.size);
          for (final span in text.spans(next, clip)) {
            yield (child, span);
          }
      }
    }
  }

  if (svg.chain.any(SvgEffects.on)) return;
  final root = scene.root!;
  final inverse = Matrix4.tryInvert(placeOf(root, svg));
  if (inverse == null) return;
  Rect window() {
    var visible = placed(root, svg, svg.rect);
    for (var up = svg.anchor; up != null; up = up.anchor) {
      if (!up.clips) continue;
      if (up.style.scrollsX || up.style.scrollsY) return visible;
      visible = visible.intersect(placed(root, up, up.inner));
    }
    return visible.intersect(scene.whole);
  }

  final visible = window();
  if (visible.isEmpty) return;
  final clip = svg.rect.intersect(MatrixUtils.transformRect(inverse, visible));
  yield* visit(svg, viewOf(svg), svgMatrix(svg, svg.contentRect), clip);
}
