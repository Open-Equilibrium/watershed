import 'package:flutter/widgets.dart';

import 'css_box.dart';
import 'css_svg_shape.dart';
import 'css_transform.dart';

typedef WordBounds = Rect? Function(Box text);

abstract interface class Bounded() {
  Rect? get bounds;
}

Matrix4? shapeMatrix(Box box, Rect view, {WordBounds? worded, Rect? bounds}) {
  final matrix = _turned(
    box,
    view,
    () => bounds ?? boundsOf(box, view, worded),
  );
  if (box.tag != 'use') return matrix;
  final x = givenLength(box, 'x', view.size) ?? 0;
  final y = givenLength(box, 'y', view.size) ?? 0;
  if (x == 0 && y == 0) return matrix;
  return (matrix ?? .identity())..translateByDouble(x, y, 0, 1);
}

Matrix4? _turned(Box box, Rect view, Rect? Function() bounds) =>
    switch (box.props['transform']) {
      _ when box.style.transformed => box.style.transform(
        _held(box, view, bounds),
      ),
      null => null,
      final attribute => attributeMatrix('$attribute'),
    };

Rect _held(Box box, Rect view, Rect? Function() bounds) =>
    const {'fill-box', 'content-box'}.contains(box.style.str('transform-box'))
    ? bounds() ?? Offset.zero & view.size
    : Offset.zero & view.size;

Rect? boundsOf(Box box, Rect view, [WordBounds? worded]) {
  if (undrawnShapes.contains(box.tag) || box.style.display == 'none') {
    return null;
  }
  switch (box.tag) {
    case 'text':
      final held = box.shapeCache;
      return worded?.call(box) ?? (held is Bounded ? held.bounds : null);
    case 'g' || 'use' || 'svg':
      final inner = box.tag == 'svg' ? innerView(box, view) : null;
      Rect? whole;
      for (final child in box.children) {
        var part = boundsOf(child, inner?.view ?? view, worded);
        if (part == null) continue;
        if (shapeMatrix(child, inner?.view ?? view, bounds: part)
            case final matrix?) {
          part = MatrixUtils.transformRect(matrix, part);
        }
        if (inner != null) part = MatrixUtils.transformRect(inner.matrix, part);
        whole = whole?.expandToInclude(part) ?? part;
      }
      return whole;
    default:
      return outlinedShapes.contains(box.tag)
          ? shapeOf(box, view.size).bounds
          : null;
  }
}
