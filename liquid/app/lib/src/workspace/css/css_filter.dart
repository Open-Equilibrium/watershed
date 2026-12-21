import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/painting.dart';

import 'css_limits.dart';
import 'css_value.dart';

double blurOf(num radius) => radius.clamp(0, maxBlur).toDouble();

final _spread = ui.ImageFilter.isShaderFilterSupported ? 1.14 : 1.0;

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

ui.ImageFilter? imageFilter(List<Object?> filters, {Rect? within}) {
  ui.ImageFilter? made;
  for (final raw in filters) {
    final part = raw! as List<Object?>;
    final name = '${part[0]}';
    if (name == 'drop-shadow') continue;
    final amount = number(part[1]);
    if (name == 'blur' && amount <= 0) continue;
    final ui.ImageFilter? next = name == 'blur'
        ? ui.ImageFilter.blur(
            sigmaX: soft(amount),
            sigmaY: soft(amount),
            tileMode: TileMode.decal,
            bounds: within,
          )
        : _colourFilter(name, amount);
    if (next == null) continue;
    made = made == null
        ? next
        : ui.ImageFilter.compose(outer: next, inner: made);
  }
  return made;
}

ColorFilter? colourFilter(String name, double amount) =>
    _colourFilter(name, amount);
