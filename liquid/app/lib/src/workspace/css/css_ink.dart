import 'dart:math' as math;
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/painting.dart';
import 'package:vector_math/vector_math_64.dart' show Matrix4;

import 'css_fonts.dart';
import 'css_limits.dart';
import 'css_upright.dart';

typedef ImageSource = ui.Image? Function(String name);

abstract interface class Drawing {
  Size? natural(Size room, double zoom);

  void paint(Canvas canvas, Rect rect, double zoom);
}

void cutBy(ui.Canvas canvas, void Function() shape, void Function() source) {
  canvas.saveLayer(null, ui.Paint());
  shape();
  canvas.saveLayer(null, ui.Paint()..blendMode = ui.BlendMode.srcIn);
  source();
  canvas
    ..restore()
    ..restore();
}

double level(double place) => (place + 1 / 1024).roundToDouble() - place;

Rect snapped(Rect rect, Offset away) {
  final place = rect.shift(away);
  return Rect.fromLTRB(
    place.left.roundToDouble(),
    place.top.roundToDouble(),
    place.right.roundToDouble(),
    place.bottom.roundToDouble(),
  ).shift(-away);
}

const _tail = 0.25;

final class AppInk {
  AppInk({required this.fonts, required this.images, this.settled = _always});

  CssFonts fonts;
  final ImageSource images;
  final bool Function(String name) settled;
  double ratio = 1;
  Map<String, Drawing> drawings = const {};
  double scale = 1;
  Matrix4? under;
  Upright? _space;
  var _dashes = maxDashes;
  var _tilePixels = maxTilePixels;
  var _marks = maxMarks;
  var _glows = maxGlows;
  var _filterLayers = maxFilterLayers;

  static bool _always(String name) => true;

  void renew() {
    _dashes = maxDashes;
    _tilePixels = maxTilePixels;
    _marks = maxMarks;
    _glows = maxGlows;
    _filterLayers = maxFilterLayers;
  }

  Upright upright(Float64List matrix) {
    final under = this.under;
    if (under == null) return Upright(matrix, scale);
    _space ??= Upright(under.storage, scale);
    final whole = under.multiplied(Matrix4.fromFloat64List(matrix));
    return Upright(whole.storage, scale);
  }

  Offset eased(Float64List matrix) {
    if (!ui.ImageFilter.isShaderFilterSupported) return Offset.zero;
    final space = upright(matrix);
    final turn = space.redo?.storage;
    if (turn == null || turn[0].abs() < 1e-6 || turn[1].abs() < 1e-6) {
      return Offset.zero;
    }
    return const Offset(-0.55, 0.12) / (space.scale * space.grow);
  }

  void beneath(Matrix4? place, void Function() paint) {
    final (outer, space) = (under, _space);
    under = place;
    _space = null;
    paint();
    under = outer;
    _space = space;
  }

  Upright? leave() {
    final space = _space;
    under = _space = null;
    return space;
  }

  bool spendGlows(int glyphs) => (_glows -= glyphs) >= 0;

  bool spendMarks(int shapes) => (_marks -= shapes) >= 0;

  Path dashed(
    Path path,
    List<double> pattern, [
    double offset = 0,
    double grain = 1,
  ]) {
    if (grain != 1 && grain > 0 && grain.isFinite) {
      final large = dashed(
        path.transform(Matrix4.diagonal3Values(grain, grain, 1).storage),
        [for (final dash in pattern) dash * grain],
        offset * grain,
      );
      final back = Matrix4.diagonal3Values(1 / grain, 1 / grain, 1);
      return large.transform(back.storage);
    }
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
        final shown = math.min(end, metric.length) - math.max(0, at);
        if (index.isEven && shown > (length <= _tail ? 0 : _tail)) {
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
