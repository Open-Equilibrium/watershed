import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';

final class CssShaders {
  const CssShaders._();

  static ui.FragmentShader? _shadow;
  static ui.FragmentShader? _mirror;

  static bool get ready => _shadow != null;

  static Future<void> load() async {
    if (ready) return;
    final mirrors = ui.ImageFilter.isShaderFilterSupported;
    final [shadow, ...rest] = await Future.wait([
      ui.FragmentProgram.fromAsset('shaders/shadow.frag'),
      if (mirrors) ui.FragmentProgram.fromAsset('shaders/mirror.frag'),
    ]);
    _shadow = shadow.fragmentShader();
    _mirror = rest.firstOrNull?.fragmentShader();
  }

  static ui.Shader? shadow(
    RRect shape,
    double sigma,
    Color colour, {
    bool inset = false,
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
      inset ? 1 : 0,
    ]);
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
    ]);
    return shader == null ? null : ui.ImageFilter.shader(shader);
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
