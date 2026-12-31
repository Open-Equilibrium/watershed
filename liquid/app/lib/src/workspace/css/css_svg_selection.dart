import 'package:flutter/widgets.dart';

import 'css_box.dart';
import 'css_shape.dart';
import 'css_svg_effects.dart';
import 'css_svg_place.dart';
import 'css_svg_shape.dart';
import 'css_svg_text.dart';

Iterable<(Box, SvgSpan)> chartText(Box svg, TextShaper shaper) sync* {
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
              : SvgText(shaper, child, view.size);
          for (final span in text.spans(next)) {
            if (span.rect.isFinite && span.rect.overlaps(clip))
              yield (child, span);
          }
      }
    }
  }

  if (!SvgEffects.on(svg)) {
    yield* visit(svg, viewOf(svg), svgMatrix(svg, svg.contentRect), svg.rect);
  }
}
