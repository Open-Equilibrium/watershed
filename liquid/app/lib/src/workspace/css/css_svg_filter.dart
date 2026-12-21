import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/painting.dart';

import 'css_box.dart';
import 'css_filter.dart';
import 'css_ink.dart';
import 'css_limits.dart';
import 'css_style.dart';
import 'css_svg_shape.dart';
import 'css_value.dart';

final _reference = RegExp(r'''^url\(\s*["']?#([^"')]+)["']?\s*\)$''');

String? filterNamed(Box shape) =>
    _reference.firstMatch('${shape.props['filter'] ?? ''}'.trim())?.group(1);

void paintFiltered(
  Canvas canvas,
  AppInk ink,
  Box filter,
  ({Rect bounds, Rect view}) space,
  VoidCallback source,
) {
  final region = unitRect(
    filter,
    'filterUnits',
    space.bounds,
    space.view,
    const Rect.fromLTWH(-0.1, -0.1, 1.2, 1.2),
  );
  if (region.isEmpty || !region.isFinite) return;
  _SvgFilter(canvas, ink, region, space.view, source).paint(filter);
}

typedef _Result = ({VoidCallback draw, bool? linear});

final class _SvgFilter {
  _SvgFilter(this.canvas, this.ink, this.region, this.view, this.source);

  final Canvas canvas;
  final AppInk ink;
  final Rect region;
  final Rect view;
  final VoidCallback source;
  final _named = <String, _Result>{};
  _Result? _last;

  late final _Result _graphic = (
    draw: () => _layer(Paint(), source),
    linear: false,
  );
  late final _Result _alpha = (
    draw: () => _layer(
      Paint()
        ..colorFilter = const ColorFilter.mode(
          Color(0xff000000),
          BlendMode.srcIn,
        ),
      source,
    ),
    linear: null,
  );

  void paint(Box filter) {
    for (final step in filter.children.take(maxFilterSteps)) {
      final linear =
          '${handedDown(step, 'colorInterpolationFilters')}' != 'sRGB';
      final area = _areaOf(step);
      final made = _step(step, area, linear);
      if (made == null) continue;
      final result = (
        draw: () {
          canvas
            ..save()
            ..clipRect(area);
          made();
          canvas.restore();
        },
        linear: linear,
      );
      _last = result;
      if (step.props['result'] case final Object name) _named['$name'] = result;
    }
    if (_last case final last?) _in(last, false)();
  }

  Rect _areaOf(Box step) => Rect.fromLTWH(
    share(step.props['x'] ?? region.left, view.width),
    share(step.props['y'] ?? region.top, view.height),
    share(step.props['width'] ?? region.width, view.width),
    share(step.props['height'] ?? region.height, view.height),
  ).intersect(region);

  void _layer(Paint paint, VoidCallback draw) {
    if (!ink.spendLayer()) return;
    canvas.saveLayer(null, paint);
    draw();
    canvas.restore();
  }

  VoidCallback _in(_Result result, bool linear) =>
      result.linear == null || result.linear == linear
      ? result.draw
      : () => _layer(
          Paint()
            ..colorFilter = linear
                ? const ColorFilter.srgbToLinearGamma()
                : const ColorFilter.linearToSrgbGamma(),
          result.draw,
        );

  _Result _find(Object? name) => switch (name) {
    'SourceGraphic' => _graphic,
    'SourceAlpha' => _alpha,
    _ => _named['$name'] ?? _last ?? _graphic,
  };

  VoidCallback? _step(Box step, Rect area, bool linear) {
    VoidCallback read(String name) => _in(_find(step.props[name]), linear);
    final input = read('in');
    switch (step.tag) {
      case 'feGaussianBlur':
        return () => _blurred(step, input);
      case 'feOffset':
        return () => _moved(step, input);
      case 'feDropShadow':
        final colour = ColorFilter.mode(_flood(step, linear), BlendMode.srcIn);
        return () {
          _blurred(
            step,
            () => _moved(
              step,
              () => _layer(Paint()..colorFilter = colour, input),
            ),
            2,
          );
          input();
        };
      case 'feFlood':
        final colour = _flood(step, linear);
        return () => canvas.drawRect(area, Paint()..color = colour);
      case 'feMerge':
        final parts = [
          for (final node in step.children)
            _in(_find(node.props['in']), linear),
        ];
        return () {
          for (final part in parts) {
            part();
          }
        };
      case 'feComposite' || 'feBlend':
        final under = read('in2');
        final mode = step.tag == 'feBlend'
            ? blendOf(step.props['mode'])
            : _operators['${step.props['operator']}'] ?? BlendMode.srcOver;
        return () => _layer(Paint(), () {
          under();
          _layer(Paint()..blendMode = mode, input);
        });
      case 'feColorMatrix':
        final filter = _matrix(step);
        return filter == null
            ? input
            : () => _layer(Paint()..colorFilter = filter, input);
      case 'feMorphology':
        final (x, y) = _pair(step.props['radius'], 0);
        if (x <= 0 && y <= 0) return input;
        final filter = step.props['operator'] == 'dilate'
            ? ui.ImageFilter.dilate(radiusX: blurOf(x), radiusY: blurOf(y))
            : ui.ImageFilter.erode(radiusX: blurOf(x), radiusY: blurOf(y));
        return () => _layer(Paint()..imageFilter = filter, input);
    }
    return null;
  }

  void _blurred(Box step, VoidCallback input, [double usual = 0]) {
    final (x, y) = _pair(step.props['stdDeviation'], usual);
    if (x <= 0 && y <= 0) return input();
    ui.ImageFilter blur(double share) => ui.ImageFilter.blur(
      sigmaX: blurOf(x) * share,
      sigmaY: blurOf(y) * share,
      tileMode: TileMode.decal,
    );
    final filter = ui.ImageFilter.isShaderFilterSupported
        ? ui.ImageFilter.compose(outer: blur(0.96), inner: blur(0.72))
        : blur(1);
    _layer(Paint()..imageFilter = filter, input);
  }

  void _moved(Box step, VoidCallback input) {
    final usual = step.tag == 'feDropShadow' ? 2.0 : 0.0;
    canvas
      ..save()
      ..translate(
        number(step.props['dx'], usual),
        number(step.props['dy'], usual),
      );
    input();
    canvas.restore();
  }
}

const _operators = {
  'in': BlendMode.srcIn,
  'out': BlendMode.srcOut,
  'atop': BlendMode.srcATop,
  'xor': BlendMode.xor,
  'lighter': BlendMode.plus,
};

(double, double) _pair(Object? raw, double usual) {
  final parts = numbers('${raw ?? usual}');
  final first = parts.isEmpty ? usual : number(parts.first);
  return (first, parts.length > 1 ? number(parts[1]) : first);
}

Color _flood(Box step, bool linear) {
  final colour =
      colourOf(step.style.map['flood-color']) ?? const Color(0xff000000);
  double light(double part) => !linear
      ? part
      : part <= 0.04045
      ? part / 12.92
      : math.pow((part + 0.055) / 1.055, 2.4).toDouble();
  return Color.from(
    alpha: colour.a * step.style.n('flood-opacity', 1),
    red: light(colour.r),
    green: light(colour.g),
    blue: light(colour.b),
  );
}

ColorFilter? _matrix(Box step) {
  final values = [
    for (final value in numbers('${step.props['values'] ?? ''}')) number(value),
  ];
  switch (step.props['type'] ?? 'matrix') {
    case 'saturate':
      return colourFilter('saturate', values.firstOrNull ?? 1);
    case 'hueRotate':
      return colourFilter('hue-rotate', values.firstOrNull ?? 0);
    case 'luminanceToAlpha':
      return ColorFilter.matrix([
        for (var i = 0; i < 15; i++) 0,
        ...[0.2125, 0.7154, 0.0721, 0, 0],
      ]);
  }
  if (values.length != 20) return null;
  return ColorFilter.matrix([
    for (final (at, value) in values.indexed) at % 5 == 4 ? value * 255 : value,
  ]);
}
