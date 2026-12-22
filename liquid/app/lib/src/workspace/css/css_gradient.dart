import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/painting.dart';
import 'package:vector_math/vector_math_64.dart' show Matrix4;

import 'css_lerp.dart';
import 'css_shaders.dart';
import 'css_value.dart';

ui.Shader gradient(Json layer, Rect rect, [double alpha = 1]) {
  final raw = layer['s']! as List<Object?>;
  final mode = layer['r'] == true ? TileMode.repeated : TileMode.clamp;
  final size = rect.size;
  switch (layer['g']) {
    case 'linear':
      final to = layer['to'];
      double x, y;
      if (to is List) {
        final (dx, dy) = (number(to[0]), number(to[1]));
        final across = dx != 0 && dy != 0;
        x = across ? dx * size.height : dx;
        y = across ? dy * size.width : dy;
        final norm = math.sqrt(x * x + y * y);
        (x, y) = (x / norm, y / norm);
      } else {
        final angle = number(layer['a']) * math.pi / 180;
        (x, y) = (math.sin(angle), -math.cos(angle));
      }
      final length = (size.width * x).abs() + (size.height * y).abs();
      final (colours, places) = _stopsOf(raw, length, alpha);
      final start = rect.center - Offset(x, y) * (length / 2);
      final along = Offset(x, y) * length;
      final (first, last) = _span(places, mode);
      final turned = Matrix4.translationValues(start.dx, start.dy, 0)
        ..rotateZ(math.atan2(y, x))
        ..scaleByDouble(length, length, 1, 1);
      final even = _ramp(Ramp.linear, turned, colours, places, mode);
      if (even != null) return even;
      final (made, at) = _premixed(colours, places);
      return ui.Gradient.linear(
        start + along * first,
        start + along * last,
        made,
        _within(at, first, last),
        mode,
      );
    case 'conic':
      final centre = rect.topLeft + positionOf(layer['at'], size);
      final (colours, places) = _stopsOf(raw, 100, alpha);
      final (first, last) = _span(places, mode);
      final turned = Matrix4.translationValues(centre.dx, centre.dy, 0)
        ..rotateZ((number(layer['a']) - 90) * math.pi / 180);
      final even = _ramp(Ramp.sweep, turned, colours, places, mode);
      if (even != null) return even;
      final (made, at) = _premixed(colours, places);
      return ui.Gradient.sweep(
        centre,
        made,
        _within(at, first, last),
        mode,
        first * 2 * math.pi,
        last * 2 * math.pi,
        (turned..translateByDouble(-centre.dx, -centre.dy, 0, 1)).storage,
      );
    default:
      final at = positionOf(layer['at'], size);
      final centre = rect.topLeft + at;
      final radii = _radii(layer, size, at);
      final (colours, places) = _stopsOf(raw, radii.width, alpha);
      final (first, last) = _span(places, mode);
      final placed = Matrix4.translationValues(centre.dx, centre.dy, 0);
      final even = _ramp(
        Ramp.radial,
        placed.clone()..scaleByDouble(radii.width, radii.height, 1, 1),
        colours,
        places,
        mode,
      );
      if (even != null) return even;
      final squash = radii.height / math.max(radii.width, 1e-6);
      final (made, spots) = _premixed(colours, places);
      return ui.Gradient.radial(
        centre,
        math.max(radii.width * last, 1e-3),
        made,
        _within(spots, 0, last),
        mode,
        (placed
              ..scaleByDouble(1, squash, 1, 1)
              ..translateByDouble(-centre.dx, -centre.dy, 0, 1))
            .storage,
      );
  }
}

ui.Shader? _ramp(
  Ramp kind,
  Matrix4 place,
  List<Color> colours,
  List<double> places,
  TileMode mode,
) => CssShaders.ramp(
  kind,
  place,
  colours,
  places,
  span: mode == TileMode.repeated ? (places.first, places.last) : null,
);

(List<Color>, List<double>) _stopsOf(
  List<Object?> raw,
  double length,
  double alpha,
) {
  if (raw.isEmpty) {
    return (const [Color(0x00000000), Color(0x00000000)], const [0, 1]);
  }
  final colours = <Color>[];
  final places = <double?>[];
  final hints = <int>{};
  for (final (index, entry) in raw.indexed) {
    final [colour, place] = entry! as List<Object?>;
    if (colour == null) hints.add(index);
    colours.add(colourOf(colour) ?? const Color(0x00000000));
    places.add(
      place == null ? null : resolve(place, length) / math.max(length, 1e-6),
    );
  }
  places.first ??= 0;
  places.last ??= 1;
  for (var i = 1; i < places.length; i++) {
    if (places[i] != null) continue;
    final next = places.indexWhere((place) => place != null, i);
    final from = places[i - 1]!;
    places[i] = from + (places[next]! - from) / (next - i + 1);
  }
  var least = double.negativeInfinity;
  for (var i = 0; i < places.length; i++) {
    places[i] = least = math.max(least, places[i]!);
  }
  for (final hint in hints.toList().reversed) {
    if (hint == 0 || hint == colours.length - 1) continue;
    _bend(colours, places, hint);
  }
  final (made, at) = (<Color>[], <double>[]);
  for (var i = 0; i < colours.length; i++) {
    least = places[i]!;
    final colour = colours[i];
    if (colour.a == 0) {
      if (i > 0) {
        made.add(colours[i - 1].withValues(alpha: 0));
        at.add(least);
      }
      if (i < colours.length - 1) {
        made.add(colours[i + 1].withValues(alpha: 0));
        at.add(least);
      }
    } else {
      made.add(colour);
      at.add(least);
    }
  }
  return (
    [
      for (final colour in made)
        alpha == 1 ? colour : colour.withValues(alpha: colour.a * alpha),
    ],
    at,
  );
}

void _bend(List<Color> colours, List<double?> places, int hint) {
  final (left, at, right) = (
    places[hint - 1]!,
    places[hint]!,
    places[hint + 1]!,
  );
  final (from, to) = (colours[hint - 1], colours[hint + 1]);
  final (before, after) = (at - left, right - at);
  if (before == after) {
    colours.removeAt(hint);
    places.removeAt(hint);
    return;
  }
  if (before <= 0 || after <= 0) {
    colours[hint] = before <= 0 ? to : from;
    return;
  }
  final steps = before > after
      ? [
          for (var step = 7; step < 13; step++) left + before * step / 13,
          at,
          at + after / 3,
          at + after * 2 / 3,
        ]
      : [
          left + before / 3,
          left + before * 2 / 3,
          at,
          for (var step = 1; step < 7; step++) at + after * step / 13,
        ];
  final bent = math.log(0.5) / math.log(before / (right - left));
  double share(double place) =>
      math.pow((place - left) / (right - left), bent).toDouble();
  colours.replaceRange(hint, hint + 1, [
    for (final step in steps) mixed(from, to, share(step)),
  ]);
  places.replaceRange(hint, hint + 1, steps);
}

const _mixes = 24;

(List<Color>, List<double>) _premixed(List<Color> colours, List<double> at) {
  final (made, places) = ([colours.first], [at.first]);
  for (var i = 1; i < colours.length; i++) {
    final (from, to) = (colours[i - 1], colours[i]);
    if (from.a != to.a && from.a > 0 && to.a > 0 && at[i] > at[i - 1]) {
      for (var step = 1; step < _mixes; step++) {
        made.add(mixed(from, to, step / _mixes));
        places.add(at[i - 1] + (at[i] - at[i - 1]) * step / _mixes);
      }
    }
    made.add(to);
    places.add(at[i]);
  }
  return (made, places);
}

(double, double) _span(List<double> places, TileMode mode) {
  final (first, last) = (places.first, places.last);
  if (mode == TileMode.repeated && last > first) return (first, last);
  return (math.min(0, first), math.max(1, last));
}

List<double> _within(List<double> places, double first, double last) => [
  for (final place in places) ((place - first) / (last - first)).clamp(0, 1),
];

Size _radii(Json layer, Size size, Offset at) {
  final given = layer['size'];
  final circle = layer['circle'] == true;
  if (given is List) {
    final x = resolve(given[0], size.width);
    return Size(x, circle ? x : resolve(given[1], size.height));
  }
  final (left, right) = (at.dx.abs(), (size.width - at.dx).abs());
  final (top, bottom) = (at.dy.abs(), (size.height - at.dy).abs());
  final closest = '$given'.startsWith('closest');
  final pick = closest ? math.min<double> : math.max<double>;
  final (x, y) = (pick(left, right), pick(top, bottom));
  if ('$given'.endsWith('side')) {
    final one = pick(x, y);
    return circle ? Size.square(one) : Size(x, y);
  }
  if (circle) return Size.square(math.sqrt(x * x + y * y));
  return Size(x * math.sqrt2, y * math.sqrt2);
}
