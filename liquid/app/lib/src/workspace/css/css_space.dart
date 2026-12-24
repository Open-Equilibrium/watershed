import 'dart:math' as math;
import 'dart:ui';

import 'package:flutter/foundation.dart' show mergeSort;
import 'package:flutter/painting.dart' show MatrixUtils;
import 'package:vector_math/vector_math_64.dart' show Matrix4, Vector3, Vector4;

import 'css_box.dart';
import 'css_ink.dart';
import 'css_limits.dart';
import 'css_transform.dart';
import 'css_value.dart';

Matrix4? _own(Box box) {
  final parent = box.parent;
  final deep = parent?.style.perspective ?? 0;
  if (box.flat || !box.style.transformed && deep <= 0) return null;
  final inside = const {
    'content-box',
    'fill-box',
  }.contains(box.style.str('transform-box'));
  final held = inside ? box.contentRect : box.rect;
  final matrix = box.style.transform(held, usual: held.center);
  if (deep > 0) {
    final origin = parent!.style.map['perspective-origin'] == null
        ? parent.size.center(.zero)
        : positionOf(parent.style.map['perspective-origin'], parent.size);
    final at = origin - box.pos;
    matrix.leftMultiply(
      .translationValues(at.dx, at.dy, 0)
        ..multiply(.identity()..setEntry(3, 2, -1 / deep))
        ..translateByDouble(-at.dx, -at.dy, 0, 1),
    );
  }
  return finite(matrix);
}

Matrix4 _flat(Matrix4 matrix) => matrix.clone()..setRow(2, Vector4(0, 0, 1, 0));

Matrix4? boxMatrix(Box box) => switch (_own(box)) {
  final matrix? => _flat(matrix),
  null => null,
};

Matrix4? _turn(Box box) {
  final matrix = box.style.transformed ? boxMatrix(box) : null;
  if (matrix == null) return null;
  final storage = matrix.storage;
  final plain = Matrix4.translationValues(storage[12], storage[13], 0);
  return matrix == plain ? null : matrix;
}

Offset seatOf(Box box) {
  var moved = Offset.zero;
  for (Box? up = box; up != null; up = up.anchor) {
    if (identical(up, up.owner) && _turn(up) != null) {
      return box.global + moved - up.global;
    }
    moved += up.columns?.moved ?? .zero;
  }
  return box.global + moved;
}

Offset seated(Box box) {
  if (_turn(box) == null) return .zero;
  final outer = box.anchor == null ? box.global : box.global - _origin(box);
  return Offset(level(outer.dx), level(outer.dy));
}

Offset _origin(Box box) {
  final parent = box.anchor!;
  return parent.global - seatOf(parent);
}

bool inSpace(Box box) => box.parent?.style.deepens ?? false;

Box spaceOf(Box box) => inSpace(box) ? spaceOf(box.parent!) : box;

Matrix4 _placed(Box box) {
  final own = _own(box) ?? .identity();
  if (!inSpace(box)) return own;
  final parent = box.parent!;
  final by = box.global - parent.global;
  return finite(
    _placed(parent)
      ..translateByDouble(by.dx, by.dy, 0, 1)
      ..multiply(own),
  );
}

Matrix4 spaceMatrix(Box box) => _flat(_placed(box));

bool turnedAway(Box box) {
  if (!box.style.turns) return false;
  final matrix = _placed(box);
  Offset at(double x, double y) =>
      MatrixUtils.transformPoint(matrix, Offset(x, y));
  final (a, b, c) = (at(0, 0), at(10, 0), at(0, 10));
  final (u, v) = (b - a, c - a);
  return u.dx * v.dy - u.dy * v.dx < 0;
}

final class Plane(
  final Box box,
  final Matrix4 matrix,
  final List<Offset> _corners,
  final List<Vector4> _points, {
  final bool cut = false,
}) {
  factory Plane.of(Box box) {
    final matrix = _placed(box);
    final rect = box.rect;
    final corners = [
      rect.topLeft,
      rect.topRight,
      rect.bottomRight,
      rect.bottomLeft,
    ];
    return Plane(box, _flat(matrix), corners, [
      for (final corner in corners) _deepPoint(matrix, corner),
    ]);
  }

  Path? shape(Offset at) =>
      cut ? (Path()..addPolygon(_corners, true)).shift(at) : null;

  late final _seen = [for (final point in _points) point.xyz / point.w];

  double get depth =>
      _seen.fold(0.0, (sum, point) => sum + point.z) / _seen.length;

  Vector3 get _normal {
    final normal = (_seen[1] - _seen[0]).cross(_seen[2] - _seen[0]);
    if (normal.length2 < 1e-9) return Vector3(0, 0, 1);
    normal.normalize();
    return normal.z < 0 ? -normal : normal;
  }

  Plane? _half(List<double> far, {required bool front}) {
    final (corners, points) = (<Offset>[], <Vector4>[]);
    for (var i = 0; i < _points.length; i++) {
      final j = (i + 1) % _points.length;
      final (a, b) = (far[i] * _points[i].w, far[j] * _points[j].w);
      if (front ? a >= 0 : a <= 0) {
        corners.add(_corners[i]);
        points.add(_points[i]);
      }
      if (a * b < 0) {
        final share = a / (a - b);
        corners.add(Offset.lerp(_corners[i], _corners[j], share)!);
        points.add(_points[i] + (_points[j] - _points[i]) * share);
      }
    }
    return corners.length < 3
        ? null
        : Plane(box, matrix, corners, points, cut: true);
  }
}

Vector4 _deepPoint(Matrix4 matrix, Offset at) {
  final found = matrix.transformed(Vector4(at.dx, at.dy, 0, 1));
  return found..w = math.max(found.w, 1e-3);
}

List<Plane> planesOf(Box root) {
  final found = <Plane>[];
  void visit(Box box) {
    if (box.style.deepens || !turnedAway(box)) {
      final plane = Plane.of(box);
      if (inverts(plane.matrix)) found.add(plane);
    }
    if (!box.style.deepens) return;
    box.layers.where((layer) => identical(layer.parent, box)).forEach(visit);
  }

  visit(root);
  final room = _Room(math.max(maxPlanes - found.length, 0));
  if (_ordered(found, room) case final ordered when room.left) return ordered;
  final deep = [for (final plane in found) (plane, plane.depth)];
  mergeSort(deep, compare: (a, b) => a.$2.compareTo(b.$2));
  return [for (final (plane, _) in deep) plane];
}

final class _Room(var int _cuts) {
  var _steps = maxPlaneSteps;

  bool get left => _cuts >= 0 && _steps >= 0;
}

List<Plane> _ordered(List<Plane> all, _Room room) {
  if (all.length < 2 || !room.left) return all;
  final first = all.first;
  final normal = first._normal;
  final level = normal.dot(first._seen.first);
  final (behind, within, before) = (<Plane>[], [first], <Plane>[]);
  for (final plane in all.skip(1)) {
    room._steps--;
    if (!room.left) return all;
    final far = [
      for (final point in plane._seen)
        switch (normal.dot(point) - level) {
          final by when by.abs() < 0.05 => 0.0,
          final by => by,
        },
    ];
    final (front, back) = (far.any((by) => by > 0), far.any((by) => by < 0));
    if (front && back) {
      room._cuts--;
      if (plane._half(far, front: true) case final half?) before.add(half);
      if (plane._half(far, front: false) case final half?) behind.add(half);
    } else {
      (front
              ? before
              : back
              ? behind
              : within)
          .add(plane);
    }
  }
  return [..._ordered(behind, room), ...within, ..._ordered(before, room)];
}
