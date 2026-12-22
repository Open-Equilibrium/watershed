import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/painting.dart';

import 'css_limits.dart';
import 'css_upright.dart';
import 'css_value.dart';

double blurOf(num radius) => radius.clamp(0, maxBlur).toDouble();

final _short = ui.ImageFilter.isShaderFilterSupported;

final _spread = _short ? 1.14 : 1.0;

const _halves = [
  (0.84, 0.84),
  (0.72, 1.12),
  (0.64, 1.08),
  (0.92, 0.92),
  (0.84, 1.0),
  (0.92, 0.88),
  (0.72, 0.96),
  (0.88, 0.88),
  (0.84, 0.92),
  (0.84, 0.88),
  (0.88, 0.88),
  (0.84, 0.84),
];

const _near = {8: 1.04, 9: 1.02, 13: 0.94, 15: 1.05, 20: 1.02};

const _wides = [
  1,
  1,
  1.02,
  1.05,
  1.03,
  1.02,
  1.018,
  0.972,
  0.975,
  0.985,
  0.988,
  0.988,
  0.987,
  0.99,
  0.993,
  0.98,
  0.971,
  0.96,
  0.955,
  0.995,
  1.025,
  1.028,
  1.01,
  1,
  1,
  0.99,
  0.975,
];

double _shrunk(double sigma) {
  final steps = (math.log(4 / sigma) / math.ln2).round();
  return math.pow(2, steps.clamp(sigma < 186 ? -3 : -4, 0)).toDouble();
}

ui.ImageFilter blurred(num radius, Upright space, [num? down]) {
  final (x, y) = (_passes(radius, space), _passes(down ?? radius, space));
  ui.ImageFilter blur(double across, double down) => ui.ImageFilter.blur(
    sigmaX: across,
    sigmaY: down,
    tileMode: TileMode.decal,
  );
  final first = blur(x.$1, y.$1);
  if (x.$2 == 0 && y.$2 == 0) return first;
  return ui.ImageFilter.compose(outer: blur(x.$2, y.$2), inner: first);
}

(double, double) _passes(num radius, Upright space) {
  final whole = blurOf(radius) * space.grow;
  final scale = space.scale;
  if (!_short || whole == 0) return (whole, 0);
  final asked = whole * scale;
  final wide = _wides.elementAtOrNull(math.max(0, (asked / 4).round() - 7));
  final fit = asked < 30 ? _near[asked.round()] : wide;
  final drawn = asked * (fit ?? 1);
  final (first, second) = switch (drawn) {
    > 13 => (0.88, 0.76),
    > 6.75 => (0.8, 0.88),
    _ => _halves[math.max((drawn * 2).round() - 2, 0)],
  };
  double made(double sigma) => sigma * (1 + 0.0034 * sigma);
  return (
    made(drawn / scale * first),
    made(drawn / scale * second) * _shrunk(first * drawn),
  );
}

final _marked = _short
    ? const [
        1.02,
        1.07,
        1.13,
        1.04,
        0.91,
        0.92,
        0.94,
        0.93,
        0.95,
        0.96,
        0.97,
        0.97,
        0.97,
        0.96,
        0.96,
      ]
    : const [1.08, 1.16, 1.12, 1.1, 0.95, 0.96, 0.98, 0.98, 0.99, 0.99];

ui.ImageFilter shaded(num blur, Upright space) {
  final sigma = blurOf(blur) / 2;
  final whole = sigma * space.grow * space.scale;
  final wide = _marked.elementAtOrNull(math.max(0, whole.round() - 1)) ?? 1;
  return blurred(sigma * wide, space);
}

double soft(num radius) => blurOf(radius) * _spread;

double sigma(num radius) => blurOf(radius) / 2;

ColorFilter? _colourFilter(String name, double amount) {
  List<double> mix(double r, double g, double b) => [
    r + (1 - r) * amount,
    g - g * amount,
    b - b * amount,
    0,
    0,
    r - r * amount,
    g + (1 - g) * amount,
    b - b * amount,
    0,
    0,
    r - r * amount,
    g - g * amount,
    b + (1 - b) * amount,
    0,
    0,
    0,
    0,
    0,
    1,
    0,
  ];
  List<double> scaled(double by, double add) => [
    by,
    0,
    0,
    0,
    add,
    0,
    by,
    0,
    0,
    add,
    0,
    0,
    by,
    0,
    add,
    0,
    0,
    0,
    1,
    0,
  ];
  switch (name) {
    case 'brightness':
      return ColorFilter.matrix(scaled(amount, 0));
    case 'contrast':
      return ColorFilter.matrix(scaled(amount, 127.5 * (1 - amount)));
    case 'invert':
      return ColorFilter.matrix(scaled(1 - 2 * amount, 255 * amount));
    case 'opacity':
      return ColorFilter.matrix([
        1,
        0,
        0,
        0,
        0,
        0,
        1,
        0,
        0,
        0,
        0,
        0,
        1,
        0,
        0,
        0,
        0,
        0,
        amount,
        0,
      ]);
    case 'saturate':
      return ColorFilter.matrix(mix(0.213, 0.715, 0.072));
    case 'grayscale':
      amount = 1 - math.min(1, amount);
      return ColorFilter.matrix(mix(0.2126, 0.7152, 0.0722));
    case 'sepia':
      final rest = 1 - math.min(1, amount);
      return ColorFilter.matrix([
        0.393 + 0.607 * rest,
        0.769 - 0.769 * rest,
        0.189 - 0.189 * rest,
        0,
        0,
        0.349 - 0.349 * rest,
        0.686 + 0.314 * rest,
        0.168 - 0.168 * rest,
        0,
        0,
        0.272 - 0.272 * rest,
        0.534 - 0.534 * rest,
        0.131 + 0.869 * rest,
        0,
        0,
        0,
        0,
        0,
        1,
        0,
      ]);
    case 'hue-rotate':
      final turn = amount * math.pi / 180;
      final (c, s) = (math.cos(turn), math.sin(turn));
      return ColorFilter.matrix([
        0.213 + c * 0.787 - s * 0.213,
        0.715 - c * 0.715 - s * 0.715,
        0.072 - c * 0.072 + s * 0.928,
        0,
        0,
        0.213 - c * 0.213 + s * 0.143,
        0.715 + c * 0.285 + s * 0.140,
        0.072 - c * 0.072 - s * 0.283,
        0,
        0,
        0.213 - c * 0.213 - s * 0.787,
        0.715 - c * 0.715 + s * 0.715,
        0.072 + c * 0.928 + s * 0.072,
        0,
        0,
        0,
        0,
        0,
        1,
        0,
      ]);
  }
  return null;
}

List<ColorFilter>? tints(List<Object?> filters) {
  final made = <ColorFilter>[];
  for (final raw in filters) {
    final part = raw! as List<Object?>;
    final name = '${part[0]}';
    if (name == 'drop-shadow' || name == 'blur' && number(part[1]) <= 0) {
      continue;
    }
    final next = name == 'blur' ? null : _colourFilter(name, number(part[1]));
    if (next == null) return null;
    made.add(next);
  }
  return made;
}

bool namesFilter(Object? filter) => filter is List && filter.first == 'url';

bool changes(List<Object?> filters) =>
    imageFilter(filters, const Upright.plain()) != null;

ui.ImageFilter? imageFilter(
  List<Object?> filters,
  Upright space, {
  ui.ImageFilter? first,
}) {
  ui.ImageFilter? made;
  for (final raw in filters) {
    final part = raw! as List<Object?>;
    final name = '${part[0]}';
    if (name == 'drop-shadow') continue;
    final amount = number(part[1]);
    if (name == 'blur' && amount <= 0) continue;
    final ui.ImageFilter? next = name == 'blur'
        ? blurred(amount, space)
        : _colourFilter(name, amount);
    if (next == null) continue;
    made = made == null
        ? next
        : ui.ImageFilter.compose(outer: next, inner: made);
  }
  if (made == null || first == null) return made;
  return ui.ImageFilter.compose(outer: made, inner: first);
}

ColorFilter? colourFilter(String name, double amount) =>
    _colourFilter(name, amount);
