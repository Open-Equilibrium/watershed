import 'dart:math' as math;
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';

import 'css_fonts.dart';
import 'css_limits.dart';
import 'css_metered.dart';
import 'css_upright.dart';

const pickedInk = Color(0x803297fd);

typedef ImageSource = ui.Image? Function(String name);
typedef CanvasSource = ui.Image? Function(int id);

abstract interface class Drawing() {
  Size? natural(Size room, double zoom);

  void paint(Canvas canvas, Rect rect, double zoom);
}

void cutBy(ui.Canvas canvas, void Function() shape, void Function() source) {
  canvas.saveLayer(null, ui.Paint());
  shape();
  canvas.saveLayer(null, ui.Paint()..blendMode = .srcIn);
  source();
  canvas
    ..restore()
    ..restore();
}

double level(double place) => (place + 1 / 1024).roundToDouble() - place;

Rect snapped(Rect rect, Offset away) {
  final place = rect.shift(away);
  return .fromLTRB(
    place.left.roundToDouble(),
    place.top.roundToDouble(),
    place.right.roundToDouble(),
    place.bottom.roundToDouble(),
  ).shift(-away);
}

const _tail = 0.25;
const boxesCut =
    'This App draws more than Liquid can show. Some of its boxes are missing.';
const canvasCut =
    'A canvas in this App draws more than Liquid can show. Part of it is missing.';

final class AppInk({
  required var CssFonts fonts,
  required final ImageSource images,
  final CanvasSource canvases = _blank,
  final bool Function(String name) settled = _always,
  final void Function(String notice)? cut,
}) {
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
  var _repeats = maxRepeatWork;

  var _canvas = false;

  late final _work = Work(() => cut?.call(_canvas ? canvasCut : boxesCut));
  final _passing = <ui.Picture>[];

  static bool _always(String name) => true;

  static ui.Image? _blank(int id) => null;

  void spend(int cost) => _work.spend(cost);

  bool affords(num cost) => cost < _work.left / 2;

  void paint(PaintingContext context, PaintingContextCallback draw) {
    renew();
    final metered = MeteredContext(context, _work);
    metered.bounded(() => draw(metered, .zero));
    _passed();
  }

  void _passed() {
    for (final picture in _passing) {
      picture.dispose();
    }
    _passing.clear();
  }

  void onto(Canvas canvas, void Function(Canvas canvas) draw) {
    final metered = MeteredCanvas(canvas, _work);
    metered.bounded(() => draw(metered));
  }

  ui.Picture record(void Function(Canvas canvas) draw) => _work.record(draw);

  T inCanvas<T>(T Function() draw) {
    _canvas = true;
    try {
      return draw();
    } finally {
      _canvas = false;
    }
  }

  T ahead<T>(T Function() draw) => _work.ahead(draw);

  Recording recording() => Recording(_work);

  ui.Image tile(int width, int height, void Function(Canvas canvas) draw) {
    final picture = record(draw);
    _work.left -= Work.of(picture);
    final image = picture.toImageSync(width, height);
    picture.dispose();
    return image;
  }

  void Function() kept(Canvas canvas, void Function() draw) {
    if (canvas is! MeteredCanvas) return draw;
    void Function()? held;
    return () {
      if (held == null && _repeats > 0) {
        final before = _work.left;
        draw();
        _repeats -= before - _work.left;
        return;
      }
      final drawn = held ??= _replayed(canvas, draw);
      drawn();
    };
  }

  void Function() _replayed(MeteredCanvas canvas, void Function() draw) {
    final picture = canvas.kept(draw);
    _passing.add(picture);
    return () => canvas.drawPicture(picture);
  }

  void renew() {
    _repeats = maxRepeatWork;
    _work.renew();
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
    final whole = under.multiplied(.fromFloat64List(matrix));
    return Upright(whole.storage, scale);
  }

  Offset eased(Float64List matrix) {
    if (!ui.ImageFilter.isShaderFilterSupported) return .zero;
    final space = upright(matrix);
    final turn = space.redo?.storage;
    if (turn == null || turn[0].abs() < 1e-6 || turn[1].abs() < 1e-6) {
      return .zero;
    }
    return const Offset(-0.55, 0.12) / (space.scale * space.grow);
  }

  void beneath(Matrix4? place, void Function() paint) {
    final (outer, space) = (under, _space);
    under = place;
    _space = null;
    try {
      paint();
    } finally {
      under = outer;
      _space = space;
    }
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
          made.addPath(metric.extractPath(math.max(0, at), end), .zero);
        }
        at += length;
        index++;
      }
    }
    return made;
  }

  bool spendLayer() => --_filterLayers >= 0;

  bool affordsTile(Size tile, [double wanted = 2]) =>
      tile.longestSide * wanted <= maxTileSide &&
      tile.width * tile.height * wanted * wanted <= _tilePixels;

  double tileScale(Size tile, [double wanted = 2]) {
    final most = math.min(
      maxTileSide / tile.longestSide,
      math.sqrt(_tilePixels / (tile.width * tile.height)),
    );
    final scale = math.min(wanted, math.max(most, 1 / tile.longestSide));
    _tilePixels = math.max(
      0,
      _tilePixels - tile.width * tile.height * scale * scale,
    );
    return scale;
  }
}
