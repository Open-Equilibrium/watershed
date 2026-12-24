import 'dart:math' as math;
import 'dart:ui';

typedef Json = Map<String, Object?>;

bool same(Object? a, Object? b) {
  if (identical(a, b) || a == b) return true;
  if (a is List && b is List) {
    if (a.length != b.length) return false;
    for (var i = 0; i < a.length; i++) {
      if (!same(a[i], b[i])) return false;
    }
    return true;
  }
  if (a is Map && b is Map) {
    if (a.length != b.length) return false;
    return a.keys.every((key) => b.containsKey(key) && same(a[key], b[key]));
  }
  return false;
}

Rect united(Rect a, Rect b) {
  if (b.isEmpty) return a;
  return a.isEmpty ? b : a.expandToInclude(b);
}

double number(Object? value, [double fallback = 0]) {
  final made = switch (value) {
    num() => value.toDouble(),
    String() => double.tryParse(value.replaceFirst('px', '')) ?? fallback,
    _ => fallback,
  };
  return made.isFinite ? made : fallback;
}

List<double> numbers(String text) => [
  for (final part in text.trim().split(RegExp(r'[\s,]+'))) number(part, .nan),
];

double resolve(Object? value, double basis, [double fallback = 0]) =>
    number(_resolved(value, basis, fallback), fallback);

double _resolved(Object? value, double basis, double fallback) {
  switch (value) {
    case num():
      return value.toDouble();
    case [final num px, final num share]:
      return px + share * basis / 100;
    case {'min': final List<Object?> parts}:
      return parts
          .map((part) => resolve(part, basis))
          .fold(.infinity, math.min);
    case {'max': final List<Object?> parts}:
      return parts
          .map((part) => resolve(part, basis))
          .fold(.negativeInfinity, math.max);
    case {'sum': final List<Object?> parts}:
      return parts.fold(0, (sum, part) => sum + resolve(part, basis));
    default:
      return fallback;
  }
}

final _colours = <String, Color>{};

Color? colourOf(Object? value) {
  if (value is! String || value.length != 9 || !value.startsWith('#')) {
    return null;
  }
  return _colours[value] ??= () {
    if (_colours.length > 4096) _colours.clear();
    final bits = int.tryParse(value.substring(1), radix: 16) ?? 0;
    return Color((bits >> 8) | ((bits & 0xff) << 24));
  }();
}

String hexOf(Color colour) {
  String two(double part) =>
      (part * 255).round().clamp(0, 255).toRadixString(16).padLeft(2, '0');
  return '#${two(colour.r)}${two(colour.g)}${two(colour.b)}${two(colour.a)}';
}

Offset positionOf(Object? value, Size space, [Size item = .zero]) {
  if (value is! List) return .zero;
  return Offset(
    resolve(value[0], space.width - item.width),
    resolve(value[1], space.height - item.height),
  );
}
