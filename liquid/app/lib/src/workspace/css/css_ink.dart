import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/painting.dart';

import 'css_fonts.dart';
import 'css_limits.dart';

typedef ImageSource = ui.Image? Function(String name);

final class AppInk {
  AppInk({required this.fonts, required this.images, this.settled = _always});

  CssFonts fonts;
  final ImageSource images;
  final bool Function(String name) settled;
  double ratio = 1;
  var _dashes = maxDashes;
  var _tilePixels = maxTilePixels;
  var _marks = maxMarks;
  var _filterLayers = maxFilterLayers;

  static bool _always(String name) => true;

  void renew() {
    _dashes = maxDashes;
    _tilePixels = maxTilePixels;
    _marks = maxMarks;
    _filterLayers = maxFilterLayers;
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

  bool spendLayer() => --_filterLayers >= 0;

  double tileScale(Size tile, [double wanted = 2]) {
    final most = math.min(
      maxTileSide / tile.longestSide,
      math.sqrt(_tilePixels / (tile.width * tile.height)),
    );
    final scale = math.min(wanted, most);
    _tilePixels -= tile.width * tile.height * scale * scale;
    return scale;
  }
}
