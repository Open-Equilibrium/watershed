import 'dart:math' as math;
import 'dart:ui';

import 'css_path.dart';
import 'css_value.dart';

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
  if (name == 'drop-shadow') return [name, 0, 0, 0, '#00000000'];
  if (_amounts[name] case final amount?) return [name, amount];
  return null;
}

final _letter = RegExp('^[a-zA-Z]');

bool _alike(List<String> a, List<String> b) {
  if (a.length != b.length) return false;
  var (arc, count) = (false, 0);
  for (final (index, token) in a.indexed) {
    final letter = _letter.hasMatch(token);
    if (letter != _letter.hasMatch(b[index]) || letter && token != b[index]) {
      return false;
    }
    if (letter) {
      if (arc && count % 7 != 0) return false;
      (arc, count) = (token == 'a' || token == 'A', 0);
    } else {
      count++;
    }
  }
  return !arc || count % 7 == 0;
}

String _bent(String from, String to, double t) {
  final (a, b) = (pathTokens(from), pathTokens(to));
  if (!_alike(a, b)) return t < 0.5 ? from : to;
  return [
    for (final (index, token) in a.indexed)
      token == b[index]
          ? token
          : '${lerpDouble(number(token), number(b[index]), t)}',
  ].join(' ');
}

bool _functions(Object? value) =>
    value is List &&
    value.every((part) => part is List && part.first is String);

const _lines = {
  'border-left-width',
  'border-top-width',
  'border-right-width',
  'border-bottom-width',
  'outline-width',
  'column-rule-width',
};

Object? _whole(Object? width) =>
    width is num && width > 0 ? math.max(1, width.floorToDouble()) : width;

bool _pictured(String name) =>
    name.endsWith('-image') || name.endsWith('-image-source');

bool glides(String name, Object? a, Object? b) =>
    name == 'visibility' || !_pictured(name) && _glides(name, a, b);

bool _glides(String name, Object? a, Object? b) =>
    name == 'd' && _alike(pathTokens('$a'), pathTokens('$b')) ||
    a is! String ||
    b is! String ||
    colourOf(a) != null && colourOf(b) != null;

Object? lerpNamed(String name, Object? a, Object? b, double t) {
  if (name == 'd' && a is String && b is String) return _bent(a, b, t);
  if (name.endsWith('-shadow') && a is List && b is List) {
    return _lerpShadows(a, b, t);
  }
  if (name == 'display' && t > 0 && t < 1 && b == 'none') return a;
  if (name == 'display' && t > 0 && a == 'none') return b;
  if (_lines.contains(name)) return _whole(lerpValue(a, b, t));
  if (_pictured(name)) return t < 0.5 ? a : b;
  if (name == 'aspect-ratio' && a is num && b is num) {
    return a * math.pow(b / a, t);
  }
  if (name != 'visibility' || a == b) return lerpValue(a, b, t);
  return t <= 0
      ? a
      : t >= 1
      ? b
      : 'visible';
}

List<Object?> _lerpShadows(List<Object?> a, List<Object?> b, double t) {
  Object? at(List<Object?> list, List<Object?> other, int i) => i < list.length
      ? list[i]
      : [0, 0, 0, 0, '#00000000', (other[i]! as List).last];
  final pairs = [
    for (var i = 0; i < math.max(a.length, b.length); i++)
      (at(a, b, i)! as List, at(b, a, i)! as List),
  ];
  if (pairs.any((pair) => pair.$1.last != pair.$2.last)) return t < 0.5 ? a : b;
  return [for (final (from, to) in pairs) lerpValue(from, to, t)! as List];
}

Object? lerpValue(Object? a, Object? b, double t) {
  if (identical(a, b)) return b;
  if (a is num && b is num) return a + (b - a) * t;
  if (a is String && b is String) {
    final (from, to) = (colourOf(a), colourOf(b));
    if (from != null && to != null) return hexOf(mixed(from, to, t));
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

Color mixed(Color a, Color b, double t) {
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
