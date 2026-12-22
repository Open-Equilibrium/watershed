import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/painting.dart';

import 'css_box.dart';
import 'css_limits.dart';
import 'css_value.dart';

typedef DrawLayer = void Function(Paint paint, VoidCallback draw);

typedef _Rise = ({double from, double to, double by, double start});

typedef _Curve = ({
  double start,
  List<_Rise> rises,
  double? slope,
  double intercept,
});

_Curve _curve(double start, List<_Rise> rises) =>
    (start: start, rises: rises, slope: null, intercept: 0);

const _bends = 16;
const _down = 0.498;

bool _plain(_Curve curve) => curve.slope == 1 && curve.intercept == 0;
const _channels = ['feFuncR', 'feFuncG', 'feFuncB', 'feFuncA'];

VoidCallback transferred(Box step, DrawLayer layer, VoidCallback source) {
  final curves = [
    for (final name in _channels)
      _curveOf(step.children.where((child) => child.tag == name).lastOrNull),
  ];
  if (curves.every((curve) => curve.slope != null)) {
    final matrix = ColorFilter.matrix([
      for (final (row, curve) in curves.indexed) ...[
        for (var column = 0; column < 4; column++)
          column == row ? curve.slope! : 0.0,
        curve.intercept * 255 - (_plain(curve) ? 0 : _down),
      ],
    ]);
    return () => layer(Paint()..colorFilter = matrix, source);
  }
  final alpha = curves[3];
  return () => layer(Paint(), () {
    _bent(curves.sublist(0, 3), layer, _opaque(layer, source));
    layer(Paint()..blendMode = BlendMode.dstIn, () {
      if (alpha.slope case final slope?) {
        final filter = ColorFilter.matrix([
          for (var i = 0; i < 18; i++) 0.0,
          slope,
          alpha.intercept * 255 - (_plain(alpha) ? 0 : _down),
        ]);
        return layer(Paint()..colorFilter = filter, source);
      }
      layer(
        Paint()..colorFilter = _redAsAlpha,
        () => _bent([alpha, alpha, alpha], layer, _alphaAsGrey(layer, source)),
      );
    });
  });
}

const _redAsAlpha = ColorFilter.matrix([
  ...[0, 0, 0, 0, 0],
  ...[0, 0, 0, 0, 0],
  ...[0, 0, 0, 0, 0],
  ...[1, 0, 0, 0, 0],
]);

VoidCallback _opaque(DrawLayer layer, VoidCallback source) =>
    () => layer(
      Paint()
        ..colorFilter = const ColorFilter.matrix([
          ...[1, 0, 0, 0, 0],
          ...[0, 1, 0, 0, 0],
          ...[0, 0, 1, 0, 0],
          ...[0, 0, 0, 0, 255],
        ]),
      source,
    );

VoidCallback _alphaAsGrey(DrawLayer layer, VoidCallback source) =>
    () => layer(
      Paint()
        ..colorFilter = const ColorFilter.matrix([
          ...[0, 0, 0, 1, 0],
          ...[0, 0, 0, 1, 0],
          ...[0, 0, 0, 1, 0],
          ...[0, 0, 0, 0, 255],
        ]),
      source,
    );

void _bent(List<_Curve> curves, DrawLayer layer, VoidCallback source) {
  layer(Paint()..colorFilter = _flat(curves), source);
  final most = curves.map((curve) => curve.rises.length).reduce(math.max);
  for (var index = 0; index < most; index++) {
    final rises = [
      for (final curve in curves) curve.rises.elementAtOrNull(index),
    ];
    for (final falls in const [false, true]) {
      bool moves(_Rise? rise) =>
          rise != null && (falls ? rise.by < -1e-6 : rise.by > 1e-6);
      if (!rises.any(moves)) continue;
      final filter = ui.ImageFilter.compose(
        outer: ColorFilter.matrix(
          _rows([
            for (final rise in rises)
              if (!moves(rise))
                (0.0, falls ? 255.0 : 0.0)
              else if (falls)
                (rise!.by / rise.start, 255.0)
              else
                (rise!.by, _rest(rise.start) - _down),
          ]),
        ),
        inner: ColorFilter.matrix(
          _rows([
            for (final rise in rises)
              if (rise == null)
                (0.0, 0.0)
              else
                (
                  1 / (rise.to - rise.from),
                  -rise.from / (rise.to - rise.from) * 255,
                ),
          ]),
        ),
      );
      layer(
        Paint()
          ..imageFilter = filter
          ..blendMode = falls ? BlendMode.modulate : BlendMode.plus,
        source,
      );
    }
  }
}

ColorFilter _flat(List<_Curve> curves) =>
    ColorFilter.matrix(_rows([for (final curve in curves) (0.0, curve.start)]));

List<double> _rows(List<(double, double)> channels) => [
  for (final (row, (by, add)) in channels.indexed) ...[
    for (var column = 0; column < 4; column++) column == row ? by : 0.0,
    add,
  ],
  ...[0, 0, 0, 0, 255],
];

_Curve _curveOf(Box? box) {
  double at(String name, double usual) => number(box?.props[name], usual);
  final values = [
    for (final value in numbers(
      '${box?.props['tableValues'] ?? ''}',
    ).take(maxTransferLevels))
      number(value).clamp(0.0, 1.0),
  ];
  switch (box?.props['type']) {
    case 'linear':
      return _straight(at('slope', 1), at('intercept', 0));
    case 'table' when values.length > 1:
      final last = values.length - 1;
      return _through([
        for (final (index, value) in values.indexed) (index / last, value),
      ]);
    case 'table' || 'discrete' when values.length == 1:
      return _curve(_whole(values.single), const []);
    case 'discrete' when values.length > 1:
      return _curve(_whole(values.first), [
        for (var index = 1; index < values.length; index++)
          () {
            final first = (index * 255 / values.length).ceil();
            return (
              from: (first - 1) / 255,
              to: first / 255,
              by: values[index] - values[index - 1],
              start: values[index - 1],
            );
          }(),
      ]);
    case 'gamma':
      final (size, power) = (at('amplitude', 1), at('exponent', 1));
      final offset = at('offset', 0);
      return _through([
        for (var index = 0; index <= _bends; index++)
          () {
            final place = math.pow(index / _bends, 2).toDouble();
            final value = size * math.pow(place, power) + offset;
            return (place, value.isNaN ? 0.0 : value.clamp(0.0, 1.0));
          }(),
      ]);
  }
  return _straight(1, 0);
}

_Curve _straight(double slope, double intercept) {
  final turns = [
    0.0,
    1.0,
    if (slope != 0) ...[-intercept / slope, (1 - intercept) / slope],
  ].where((place) => place >= 0 && place <= 1).toSet().toList()..sort();
  final (:start, :rises, slope: _, intercept: _) = _through([
    for (final place in turns)
      (place, (slope * place + intercept).clamp(0.0, 1.0)),
  ]);
  return (start: start, rises: rises, slope: slope, intercept: intercept);
}

double _whole(double value) => (value * 255 + 1e-6).floorToDouble();

double _rest(double value) => math.max(0, value * 255 - _whole(value));

_Curve _through(List<(double, double)> nodes) =>
    _curve(_whole(nodes.first.$2), [
      for (var index = 1; index < nodes.length; index++)
        (
          from: nodes[index - 1].$1,
          to: nodes[index].$1,
          by: nodes[index].$2 - nodes[index - 1].$2,
          start: nodes[index - 1].$2,
        ),
    ]);
