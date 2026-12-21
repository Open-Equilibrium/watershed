import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/painting.dart';

import 'css_fonts.dart';
import 'css_limits.dart';

typedef ImageSource = ui.Image? Function(String name);

final class AppInk {
  AppInk({required this.fonts, required this.images});

  CssFonts fonts;
  final ImageSource images;
  var _dashes = maxDashes;
  var _tilePixels = maxTilePixels;

  void renew() {
    _dashes = maxDashes;
    _tilePixels = maxTilePixels;
  }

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
        if (index.isEven && at + length > 0) {
          made.addPath(
            metric.extractPath(math.max(0, at), at + math.max(length, 0.01)),
            Offset.zero,
          );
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
