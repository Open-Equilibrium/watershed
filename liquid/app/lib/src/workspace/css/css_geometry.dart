import 'dart:math' as math;

import 'package:flutter/painting.dart';
import 'package:flutter/rendering.dart' show PointerEvent;
import 'package:vector_math/vector_math_64.dart' show Matrix4;

import 'css_box.dart';
import 'css_value.dart';

Matrix4? boxMatrix(Box box) {
  final parent = box.parent;
  final deep = parent?.style.perspective ?? 0;
  if (!box.style.transformed && deep <= 0) return null;
  final matrix = box.style.transform(box.size);
  if (deep > 0) {
    final origin = parent!.style.map['perspective-origin'] == null
        ? parent.size.center(Offset.zero)
        : positionOf(parent.style.map['perspective-origin'], parent.size);
    final at = origin - box.pos;
    matrix.leftMultiply(
      Matrix4.translationValues(at.dx, at.dy, 0)
        ..multiply(Matrix4.identity()..setEntry(3, 2, -1 / deep))
        ..translateByDouble(-at.dx, -at.dy, 0, 1),
    );
  }
  return matrix;
}

Matrix4 _deep(Box box) {
  final own = boxMatrix(box) ?? Matrix4.identity();
  final parent = box.parent;
  if (parent == null || !parent.style.preserves) return own;
  return _deep(parent)
    ..translateByDouble(box.pos.dx, box.pos.dy, 0, 1)
    ..multiply(own);
}

bool turnedAway(Box box) {
  if (box.style.str('backface-visibility') != 'hidden') return false;
  final matrix = _deep(box);
  Offset at(double x, double y) =>
      MatrixUtils.transformPoint(matrix, Offset(x, y));
  final (a, b, c) = (at(0, 0), at(10, 0), at(0, 10));
  final (u, v) = (b - a, c - a);
  return u.dx * v.dy - u.dy * v.dx < 0;
}

Offset stuck(Box box) {
  if (box.style.position != 'sticky') return Offset.zero;
  var up = box.anchor;
  while (up != null && !up.clips) {
    up = up.anchor;
  }
  final frame = up;
  final parent = box.parent;
  if (frame == null || parent == null) return Offset.zero;
  final top = box.style.map['top'];
  if (top == null || top == 'auto') return Offset.zero;
  final at = box.global.dy - frame.global.dy - frame.border.top;
  final wanted = resolve(top, frame.inner.height) - at;
  final room =
      parent.size.height - (box.global.dy - parent.global.dy) - box.size.height;
  return Offset(0, wanted.clamp(0, math.max(0, room)));
}

Offset localTo(Box root, Box box, Offset at) {
  final chain = <Box>[];
  for (Box? up = box.owner; up != null; up = up.anchor?.owner) {
    chain.add(up);
    if (identical(up, root)) break;
  }
  var local = at;
  var from = Offset.zero;
  for (final owner in chain.reversed) {
    local -= owner.global - from + stuck(owner);
    from = owner.global;
    if (boxMatrix(owner) case final matrix? when !identical(owner, root)) {
      final inverse = Matrix4.tryInvert(
        PointerEvent.removePerspectiveTransform(matrix),
      );
      if (inverse != null) local = MatrixUtils.transformPoint(inverse, local);
    }
  }
  return local - (box.global - from);
}

double depthOf(Box box) {
  final matrix = boxMatrix(box) ?? Matrix4.identity();
  final (x, y) = (box.size.width / 2, box.size.height / 2);
  return matrix.entry(2, 0) * x + matrix.entry(2, 1) * y + matrix.entry(2, 3);
}
