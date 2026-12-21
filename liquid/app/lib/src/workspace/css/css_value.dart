import 'dart:math' as math;
import 'dart:ui';

import 'package:vector_math/vector_math_64.dart';

typedef Json = Map<String, Object?>;

double number(Object? value, [double fallback = 0]) => switch (value) {
  num() => value.toDouble(),
  String() => double.tryParse(value.replaceFirst('px', '')) ?? fallback,
  _ => fallback,
};

double resolve(Object? value, double basis, [double fallback = 0]) {
  switch (value) {
    case num():
      return value.toDouble();
    case [final num px, final num share]:
      return px + share * basis / 100;
    case {'min': final List<Object?> parts}:
      return parts.map((part) => resolve(part, basis)).reduce(math.min);
    case {'max': final List<Object?> parts}:
      return parts.map((part) => resolve(part, basis)).reduce(math.max);
    case {'sum': final List<Object?> parts}:
      return parts.fold(0, (sum, part) => sum + resolve(part, basis));
    default:
      return fallback;
  }
}

final _colours = <String, Color>{};

Color? colourOf(Object? value) {
  if (value is! String || !value.startsWith('#')) return null;
  return _colours[value] ??= () {
    if (_colours.length > 4096) _colours.clear();
    final bits = int.parse(value.substring(1), radix: 16);
    return Color((bits >> 8) | ((bits & 0xff) << 24));
  }();
}

String hexOf(Color colour) {
  String two(double part) =>
      (part * 255).round().clamp(0, 255).toRadixString(16).padLeft(2, '0');
  return '#${two(colour.r)}${two(colour.g)}${two(colour.b)}${two(colour.a)}';
}

Offset positionOf(Object? value, Size space, [Size item = Size.zero]) {
  if (value is! List) return Offset.zero;
  return Offset(
    resolve(value[0], space.width - item.width),
    resolve(value[1], space.height - item.height),
  );
}

const _identities = <String, List<Object?>>{
  'translate': [0, 0, 0],
  'scale': [1, 1, 1],
  'skew': [0, 0],
};

const _amounts = <String, num>{
  'blur': 0,
  'brightness': 1,
  'contrast': 1,
  'saturate': 1,
  'opacity': 1,
  'grayscale': 0,
  'sepia': 0,
  'invert': 0,
  'hue-rotate': 0,
};

List<Object?>? _neutral(List<Object?> part) {
  final name = part.first;
  if (name == 'rotate') return ['rotate', part[1], part[2], part[3], 0];
  if (name == 'drop-shadow') return [name, 0, 0, 0, '#00000000'];
  if (_identities[name] case final values?) return [name, ...values];
  if (_amounts[name] case final amount?) return [name, amount];
  return null;
}

bool _functions(Object? value) =>
    value is List &&
    value.every((part) => part is List && part.first is String);

Object? lerpValue(Object? a, Object? b, double t) {
  if (identical(a, b)) return b;
  if (a is num && b is num) return a + (b - a) * t;
  if (a is String && b is String) {
    final (from, to) = (colourOf(a), colourOf(b));
    if (from != null && to != null) return hexOf(_mix(from, to, t));
    return t < 0.5 ? a : b;
  }
  if (a is num && b is List && b.length == 2) return lerpValue([a, 0], b, t);
  if (b is num && a is List && a.length == 2) return lerpValue(a, [b, 0], t);
  if (a is List && b is List) {
    if (a.length != b.length && _functions(a) && _functions(b)) {
      return _lerpFunctions(a, b, t);
    }
    if (a.length != b.length) return t < 0.5 ? a : b;
    if (a.isNotEmpty && a.first is String && a.first != b.first) {
      if (!'${a.first}'.startsWith('#')) return t < 0.5 ? a : b;
    }
    return [for (var i = 0; i < a.length; i++) lerpValue(a[i], b[i], t)];
  }
  if (a is Map && b is Map) {
    if (a.length != b.length || !a.keys.every(b.containsKey)) {
      return t < 0.5 ? a : b;
    }
    return {for (final key in a.keys) '$key': lerpValue(a[key], b[key], t)};
  }
  return t < 0.5 ? a : b;
}

List<Object?> _lerpFunctions(List<Object?> a, List<Object?> b, double t) {
  final length = math.max(a.length, b.length);
  List<Object?>? at(List<Object?> list, List<Object?> other, int i) =>
      i < list.length
      ? list[i]! as List<Object?>
      : _neutral(other[i]! as List<Object?>);
  final parts = <Object?>[];
  for (var i = 0; i < length; i++) {
    final (from, to) = (at(a, b, i), at(b, a, i));
    if (from == null || to == null || from.first != to.first) {
      return t < 0.5 ? a : b;
    }
    parts.add(lerpValue(from, to, t));
  }
  return parts;
}

Color _mix(Color a, Color b, double t) {
  final alpha = a.a + (b.a - a.a) * t;
  if (alpha <= 0) return const Color(0x00000000);
  double part(double x, double y) =>
      ((x * a.a + (y * b.a - x * a.a) * t) / alpha).clamp(0, 1);
  return Color.from(
    alpha: alpha.clamp(0, 1),
    red: part(a.r, b.r),
    green: part(a.g, b.g),
    blue: part(a.b, b.b),
  );
}

Matrix4 matrixOf(List<Object?> functions, Size size) {
  final matrix = Matrix4.identity();
  for (final raw in functions) {
    final part = raw! as List<Object?>;
    double at(int index) => number(part[index]);
    double turn(int index) => at(index) * math.pi / 180;
    switch (part.first) {
      case 'translate':
        matrix.translateByDouble(
          resolve(part[1], size.width),
          resolve(part[2], size.height),
          resolve(part[3], 0),
          1,
        );
      case 'scale':
        matrix.scaleByDouble(at(1), at(2), at(3), 1);
      case 'rotate':
        final axis = Vector3(at(1), at(2), at(3));
        if (axis.length2 > 0) matrix.rotate(axis.normalized(), turn(4));
      case 'skew':
        matrix.multiply(
          Matrix4.identity()
            ..setEntry(0, 1, math.tan(turn(1)))
            ..setEntry(1, 0, math.tan(turn(2))),
        );
      case 'perspective':
        matrix.multiply(Matrix4.identity()..setEntry(3, 2, -1 / at(1)));
      case 'matrix':
        matrix.multiply(Matrix4.fromList([for (var i = 1; i < 17; i++) at(i)]));
    }
  }
  return matrix;
}
