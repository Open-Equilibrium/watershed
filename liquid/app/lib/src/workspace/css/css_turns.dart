import 'dart:math' as math;

import 'package:vector_math/vector_math_64.dart';

import 'css_lerp.dart';
import 'css_value.dart';

const _maxDepth = 16;

typedef _Parts = ({
  Vector3 place,
  Vector3 scale,
  Vector3 skew,
  Quaternion turn,
  Vector4 depth,
});

_Parts? _partsOfFlat(Matrix4 matrix) {
  double at(int row, int column) => matrix.entry(row, column);
  var (a, b, c, d) = (at(0, 0), at(1, 0), at(0, 1), at(1, 1));
  final area = a * d - b * c;
  if (area == 0) return null;
  final (x, y) = (area < 0 && a < d ? -1 : 1, area < 0 && a >= d ? -1 : 1);
  final wide = x * math.sqrt(a * a + b * b);
  (a, b) = (a / wide, b / wide);
  final slant = a * c + b * d;
  (c, d) = (c - a * slant, d - b * slant);
  final high = y * math.sqrt(c * c + d * d);
  final half = math.atan2(b, a) / 2;
  return (
    place: Vector3(at(0, 3), at(1, 3), 0),
    scale: Vector3(wide, high, 1),
    skew: Vector3(slant / high, 0, 0),
    turn: Quaternion(0, 0, math.sin(half), math.cos(half)),
    depth: Vector4(0, 0, 0, 1),
  );
}

_Parts? _partsOf(Matrix4 given) {
  double at(int row, int column) => given.entry(row, column);
  final flat = [
    for (final (row, column) in const [(0, 2), (1, 2), (2, 0), (2, 1), (2, 3)])
      at(row, column),
    for (var column = 0; column < 3; column++) at(3, column),
  ].every((value) => value == 0);
  if (flat && at(2, 2) == 1 && at(3, 3) == 1) return _partsOfFlat(given);
  if (at(3, 3) == 0) return null;
  final matrix = given.clone();
  for (var index = 0; index < 16; index++) {
    matrix.storage[index] /= at(3, 3);
  }
  final affine = matrix.clone()..setRow(3, Vector4(0, 0, 0, 1));
  final back = affine.clone();
  if (back.invert() == 0) return null;
  final depth = back.transposed().transformed(matrix.getRow(3));
  Vector3 column(int index) => matrix.getColumn(index).xyz;
  final (x, y, z) = (column(0), column(1), column(2));
  final wide = x.normalize();
  var skewXY = x.dot(y);
  y.addScaled(x, -skewXY);
  final high = y.normalize();
  skewXY /= high;
  var skewXZ = x.dot(z);
  z.addScaled(x, -skewXZ);
  var skewYZ = y.dot(z);
  z.addScaled(y, -skewYZ);
  final deep = z.normalize();
  skewXZ /= deep;
  skewYZ /= deep;
  final scale = Vector3(wide, high, deep);
  if (x.dot(y.cross(z)) < 0) {
    for (final part in [scale, x, y, z]) {
      part.negate();
    }
  }
  return (
    place: column(3),
    scale: scale,
    skew: Vector3(skewXY, skewXZ, skewYZ),
    turn: _turnOf(x, y, z),
    depth: depth,
  );
}

Quaternion _turnOf(Vector3 x, Vector3 y, Vector3 z) {
  double part(double sum) => math.sqrt(math.max(0, 1 + sum)) / 2;
  double signed(double size, double by) => by < 0 ? -size : size;
  return Quaternion(
    signed(part(x.x - y.y - z.z), y.z - z.y),
    signed(part(y.y - x.x - z.z), z.x - x.z),
    signed(part(z.z - x.x - y.y), x.y - y.x),
    part(x.x + y.y + z.z),
  );
}

Quaternion _slerp(Quaternion from, Quaternion to, double t) {
  var near = from.x * to.x + from.y * to.y + from.z * to.z + from.w * to.w;
  final sign = near < 0 ? -1.0 : 1.0;
  near = math.min(1, near * sign);
  final angle = math.acos(near);
  final whole = math.sin(angle);
  final (a, b) = whole < 1e-5
      ? (1 - t, t)
      : (math.sin((1 - t) * angle) / whole, math.sin(t * angle) / whole);
  double mix(double x, double y) => x * a + y * b * sign;
  return Quaternion(
    mix(from.x, to.x),
    mix(from.y, to.y),
    mix(from.z, to.z),
    mix(from.w, to.w),
  );
}

Matrix4 between(Matrix4 from, Matrix4 to, double t) {
  final (a, b) = (_partsOf(from), _partsOf(to));
  if (a == null || b == null) return t < 0.5 ? from : to;
  Vector3 mix(Vector3 a, Vector3 b) => a + (b - a) * t;
  final (place, skew, scale) = (
    mix(a.place, b.place),
    mix(a.skew, b.skew),
    mix(a.scale, b.scale),
  );
  final turn = _slerp(a.turn, b.turn, t)..normalize();
  final matrix = Matrix4.identity()
    ..setRow(3, a.depth + (b.depth - a.depth) * t)
    ..translateByVector3(place)
    ..multiply(Matrix4.compose(.zero(), turn, .all(1)));
  void lean(int row, int column, double by) =>
      matrix.multiply(Matrix4.identity()..setEntry(row, column, by));
  lean(1, 2, skew.z);
  lean(0, 2, skew.y);
  lean(0, 1, skew.x);
  return matrix..scaleByVector3(scale);
}

List<Object?>? _still(List<Object?> part) => switch (part.first) {
  'translate' => const ['translate', 0, 0, 0],
  'scale' => const ['scale', 1, 1, 1],
  'skew' => const ['skew', 0, 0],
  'rotate' => ['rotate', part[1], part[2], part[3], 0],
  'perspective' => const ['perspective', null],
  _ => null,
};

List<Object?>? _step(List<Object?> from, List<Object?> to, double t) {
  if (from.first != to.first) return null;
  switch (from.first) {
    case 'translate' || 'scale' || 'skew':
      return lerpValue(from, to, t)! as List<Object?>;
    case 'rotate':
      final [_, x, y, z, turn] = from;
      final axis = number(turn) == 0 ? to : from;
      if (number(to.last) != 0 && (x != to[1] || y != to[2] || z != to[3])) {
        if (number(turn) != 0) return null;
      }
      return [...axis.take(4), lerpValue(turn, to.last, t)];
    case 'perspective':
      final near = _nearness(from[1]) * (1 - t) + _nearness(to[1]) * t;
      return ['perspective', near > 0 && (1 / near).isFinite ? 1 / near : null];
  }
  return null;
}

double _nearness(Object? depth) => depth == null ? 0 : 1 / number(depth);

int _depth(List<Object?> parts) => parts.fold(0, (deep, part) {
  final own = (part! as List).first == 'between'
      ? (part as List).last as int
      : 0;
  return math.max(deep, own);
});

List<Object?> lerpTurns(List<Object?> a, List<Object?> b, double t) {
  final parts = <Object?>[];
  final (short, long) = (
    math.min(a.length, b.length),
    math.max(a.length, b.length),
  );
  for (var index = 0; index < long; index++) {
    final (from, to) = (a.elementAtOrNull(index), b.elementAtOrNull(index));
    final (one, two) = (from as List<Object?>?, to as List<Object?>?);
    final step = switch ((one ?? _still(two!), two ?? _still(one!))) {
      (final before?, final after?) => _step(before, after, t),
      _ => null,
    };
    if (step == null) {
      final rest = math.min(index, short);
      final (left, right) = (a.sublist(rest), b.sublist(rest));
      final deep = math.max(_depth(left), _depth(right)) + 1;
      if (deep > _maxDepth) return t < 0.5 ? a : b;
      return [
        ...parts,
        ['between', left, right, t, deep],
      ];
    }
    parts.add(step);
  }
  return parts;
}
