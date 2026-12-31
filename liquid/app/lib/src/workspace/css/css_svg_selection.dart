import 'package:flutter/widgets.dart';

import 'css_box.dart';
import 'css_clip.dart';
import 'css_shape.dart';
import 'css_svg_place.dart';
import 'css_svg_shape.dart';
import 'css_svg_text.dart';

Iterable<(Box, SvgSpan)> chartText(Box svg, TextShaper shaper) {
  Iterable<(Box, SvgSpan)> visit(
    Box parent,
    Rect view,
    Matrix4 matrix,
    Rect clip,
  ) sync* {
    for (final child in parent.children) {
      if (undrawn(child)) continue;
      final turn = shapeMatrix(child, view);
      final place = turn == null ? matrix : matrix.multiplied(turn);
      Rect within(Rect area) =>
          clip.intersect(MatrixUtils.transformRect(place, area));
      final cut = child.style.clip.isEmpty
          ? null
          : drawnClip(child, boundsOf(child, view) ?? .zero, view);
      final seen = cut == null || cut.worded
          ? clip
          : within(cut.path.getBounds());
      switch (child.tag) {
        case 'g' || 'use':
          yield* visit(child, view, place, seen);
        case 'svg':
          final inner = innerView(child, view);
          yield* visit(
            child,
            inner.view,
            place.multiplied(inner.matrix),
            child.clips ? seen.intersect(within(inner.port)) : seen,
          );
        case 'text':
          final held = child.shapeCache;
          final text = held is SvgText
              ? held
              : SvgText(shaper, child, view.size);
          for (final span in text.spans(place, seen)) {
            yield (child, span);
          }
      }
    }
  }

  return visit(
    svg,
    viewOf(svg),
    svgMatrix(svg, svg.contentRect),
    svg.clips ? svg.rect : .largest,
  );
}
