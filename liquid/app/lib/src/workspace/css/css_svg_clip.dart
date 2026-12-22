import 'package:flutter/painting.dart';
import 'package:vector_math/vector_math_64.dart' show Matrix4;

import 'css_box.dart';
import 'css_limits.dart';
import 'css_svg_place.dart';
import 'css_svg_shape.dart';

typedef SvgOutline = ({Path path, bool worded});

String? clipNamed(Box box) => switch (box.style.clip) {
  ['url', final String id] => id,
  _ => null,
};

Matrix4 shareMatrix(Box box, String units, Rect bounds) =>
    box.props[units] == 'objectBoundingBox'
    ? (Matrix4.translationValues(bounds.left, bounds.top, 0)
        ..scaleByDouble(bounds.width, bounds.height, 1, 1))
    : Matrix4.identity();

final class ClipBudget {
  int left = maxClipParts;
}

typedef _Held = ({Rect bounds, Rect view, SvgOutline outline});

SvgOutline? clipOutline(
  Box host,
  Rect bounds,
  Rect view, [
  ClipBudget? budget,
]) {
  final id = clipNamed(host);
  if (id == null || budget != null && budget.left-- <= 0) return null;
  final clip = shapeNamed(host, id, 'clipPath');
  if (clip == null) return null;
  final held = clip.shapeCache;
  if (held is _Held && held.bounds == bounds && held.view == view) {
    return held.outline;
  }
  final outline = _outline(clip, bounds, view, budget ?? ClipBudget());
  clip.shapeCache = (bounds: bounds, view: view, outline: outline);
  return outline;
}

SvgOutline _outline(Box clip, Rect bounds, Rect view, ClipBudget budget) {
  var (path, worded) = (Path(), false);
  for (final child in clip.children) {
    if (budget.left-- <= 0) break;
    final part = _part(child, view, budget);
    if (part == null) continue;
    worded = worded || part.worded;
    path = Path.combine(PathOperation.union, path, part.path);
  }
  final place = shapeMatrix(clip, view) ?? Matrix4.identity()
    ..multiply(shareMatrix(clip, 'clipPathUnits', bounds));
  path = path.transform(place.storage);
  if (clipOutline(clip, bounds, view, budget) case final outer?) {
    path = Path.combine(PathOperation.intersect, path, outer.path);
    worded = worded || outer.worded;
  }
  return (path: path, worded: worded);
}

SvgOutline? _part(Box child, Rect view, ClipBudget budget) {
  if (child.style.display == 'none') return null;
  SvgOutline? made;
  if (child.tag == 'use') {
    final inner = child.children.firstOrNull;
    made = inner == null || inner.tag == 'svg' || inner.tag == 'g'
        ? null
        : _part(inner, view, budget);
  } else if (!child.style.visible) {
    return null;
  } else if (child.tag == 'text') {
    made = (path: Path(), worded: true);
  } else if (outlinedShapes.contains(child.tag)) {
    final path = Path.from(pathOf(child, view.size))
      ..fillType = child.style.str('clip-rule') == 'evenodd'
          ? PathFillType.evenOdd
          : PathFillType.nonZero;
    made = (path: path, worded: false);
  }
  if (made == null) return null;
  final bounds = boundsOf(child, view) ?? Rect.zero;
  if (clipOutline(child, bounds, view, budget) case final own?) {
    made = (
      path: Path.combine(PathOperation.intersect, made.path, own.path),
      worded: made.worded || own.worded,
    );
  }
  final matrix = shapeMatrix(child, view);
  if (matrix == null) return made;
  return (path: made.path.transform(matrix.storage), worded: made.worded);
}
