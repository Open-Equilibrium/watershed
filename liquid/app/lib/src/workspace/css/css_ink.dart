import 'dart:math' as math;
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/painting.dart';
import 'package:vector_math/vector_math_64.dart' show Matrix4;

import 'css_fonts.dart';
import 'css_limits.dart';
import 'css_upright.dart';

typedef ImageSource = ui.Image? Function(String name);

final class AppInk {
  AppInk({required this.fonts, required this.images});

  CssFonts fonts;
  final ImageSource images;
  double ratio = 1;
  double scale = 1;
  Matrix4? under;
  Upright? _space;
  var _dashes = maxDashes;
  var _tilePixels = maxTilePixels;
  var _marks = maxMarks;

  void renew() {
    _dashes = maxDashes;
    _tilePixels = maxTilePixels;
    _marks = maxMarks;
  }

  Upright upright(Float64List matrix) {
    final under = this.under;
    if (under == null) return Upright(matrix, scale);
    _space ??= Upright(under.storage, scale);
    final whole = under.multiplied(Matrix4.fromFloat64List(matrix));
    return Upright(whole.storage, scale);
  }

  Upright? leave() {
    final space = _space;
    under = _space = null;
    return space;
  }

  Rect snap(Rect rect, Offset away) {
    final place = rect.shift(away);
    double even(double edge) => (edge * ratio).roundToDouble() / ratio;
    return Rect.fromLTRB(
      even(place.left),
      even(place.top),
      even(place.right),
      even(place.bottom),
    ).shift(-away);
  }

  bool spendMarks(int shapes) => (_marks -= shapes) >= 0;

  Path dashed(Path path, List<double> pattern, [double offset = 0]) {
    final total = pattern.fold(0.0, (sum, dash) => sum + dash);
    if (total <= 0) return path;
    final made = Path();
    for (final metric in path.computeMetrics()) {
      var index = 0;
      var at = -(offset % total);
      while (at < metric.length) {
        if (_dashes-- <= 0) return path;
        final length = pattern[index % pattern.length];
        final end = at + math.max(length, 0.01);
        if (index.isEven && end > 0) {
          made.addPath(metric.extractPath(math.max(0, at), end), Offset.zero);
        }
        at += length;
        index++;
      }
    }
    return made;
  }

  double tileScale(Size tile) {
    const wanted = 2.0;
    final most = math.min(
      maxTileSide / tile.longestSide,
      math.sqrt(_tilePixels / (tile.width * tile.height)),
    );
    final scale = math.min(wanted, most);
    _tilePixels -= tile.width * tile.height * scale * scale;
    return scale;
  }
}
