import 'dart:io';
import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';

enum Ramp() {
  linear,
  radial,
  sweep,
}

const _stops = 128;

final class const CssShaders._() {
  static ui.FragmentProgram? _gradient;
  static ui.FragmentShader? _shadow;
  static ui.FragmentShader? _mirror;

  static bool get ready => _shadow != null;

  static Future<void> load() async {
    if (ready) return;
    final mirrors = ui.ImageFilter.isShaderFilterSupported;
    final [gradient, shadow, ...rest] = await Future.wait([
      ui.FragmentProgram.fromAsset('shaders/gradient.frag'),
      ui.FragmentProgram.fromAsset('shaders/shadow.frag'),
      if (mirrors) ui.FragmentProgram.fromAsset('shaders/mirror.frag'),
    ]);
    _gradient = gradient;
    _shadow = shadow.fragmentShader();
    _mirror = rest.firstOrNull?.fragmentShader();
  }

  static ui.Shader? ramp(
    Ramp kind,
    Matrix4 place,
    List<Color> colours,
    List<double> places, {
    (double, double)? span,
  }) {
    if (colours.length > _stops) return null;
    final back = Matrix4.tryInvert(place);
    if (back == null) return null;
    final [a, b, _, _, c, d, ...] = back.storage;
    final last = places.last;
    return _filled(_gradient?.fragmentShader(), 0, [
      a,
      b,
      c,
      d,
      back.storage[12],
      back.storage[13],
      kind.index.toDouble(),
      span?.$1 ?? 0,
      span?.$2 ?? 0,
      colours.length.toDouble(),
      for (var index = 0; index < _stops; index++)
        ...switch (colours.elementAtOrNull(index)) {
          final colour? => [
            colour.r * colour.a,
            colour.g * colour.a,
            colour.b * colour.a,
            colour.a,
          ],
          null => const [0, 0, 0, 0],
        },
      for (var index = 0; index < _stops; index++)
        places.elementAtOrNull(index) ?? last,
    ]);
  }

  static ui.Shader? shadow(
    RRect shape,
    double sigma,
    Color colour, {
    Rect? around,
  }) {
    final held = shape.scaleRadii();
    final corners = [
      held.tlRadius,
      held.trRadius,
      held.brRadius,
      held.blRadius,
    ];
    return _filled(_shadow, 0, [
      held.left,
      held.top,
      held.right,
      held.bottom,
      for (final corner in corners) corner.x,
      for (final corner in corners) corner.y,
      colour.r,
      colour.g,
      colour.b,
      colour.a,
      math.max(sigma, 1e-3),
      _window(sigma, square: around == null && corners.every(_square)),
      around?.left ?? 0,
      around?.top ?? 0,
      around?.right ?? 0,
      around?.bottom ?? 0,
    ]);
  }

  static bool _square(Radius corner) => corner.x <= 0 || corner.y <= 0;

  static double _window(double sigma, {required bool square}) {
    if (square) return sigma * 2;
    if (sigma < 2) return 0;
    final whole = (sigma * 3 * math.sqrt(2 * math.pi) / 4 + 0.5).floor();
    return whole.isEven ? whole + 1 / 3 : whole.toDouble();
  }

  static ui.ImageFilter? mirror(Rect rect, Matrix4 place, double reach) {
    final [a, b, _, _, c, d, ...] = place.storage;
    if (rect.isEmpty || (a * d - b * c).abs() < 1e-6) return null;
    final shader = _filled(_mirror, 2, [
      rect.left,
      rect.top,
      rect.right,
      rect.bottom,
      a,
      b,
      c,
      d,
      place.storage[12],
      place.storage[13],
      reach,
      Platform.isLinux ? 0 : 1,
    ]);
    return shader == null ? null : .shader(shader);
  }

  static ui.FragmentShader? _filled(
    ui.FragmentShader? shader,
    int from,
    List<double> values,
  ) {
    if (shader == null) return null;
    for (final (index, value) in values.indexed) {
      shader.setFloat(from + index, value);
    }
    return shader;
  }
}
