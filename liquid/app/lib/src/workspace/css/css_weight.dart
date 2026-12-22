import 'dart:math' as math;
import 'dart:ui';

import 'package:flutter/foundation.dart';

final _splits =
    defaultTargetPlatform == TargetPlatform.macOS &&
    ImageFilter.isShaderFilterSupported;

double _lightOf(double r, double g, double b) =>
    0.2126 * r + 0.7152 * g + 0.0722 * b;

double _light(Color colour) => _lightOf(colour.r, colour.g, colour.b);

double _more(Color colour) {
  double coarse(double channel) => (channel * 255).round() ~/ 64 / 3;
  final light = _lightOf(coarse(colour.r), coarse(colour.g), coarse(colour.b));
  return switch (light) {
    < 0.3 || > 0.89 => 0,
    < 0.585 => 0.32,
    _ => 0.68,
  };
}

final _meets = RegExp(
  r'[\u0600-\u08ff\u0900-\u0dff\u1000-\u109f\u1780-\u17ff]',
);

typedef Coat = ({Paint ink, Paint? over});

List<Coat> coatsOf(String text, Color colour, {bool? splits}) {
  final meets = colour.a == 1 && _meets.hasMatch(text);
  return [
    for (final ink in inksOf(colour, splits: splits))
      if (meets && ink.color.a < 1)
        (ink: Paint()..color = ink.color.withValues(alpha: 1), over: ink)
      else
        (ink: ink, over: null),
  ];
}

void drawCoat(Canvas canvas, Paint? over, Rect area, VoidCallback draw) {
  if (over == null) return draw();
  canvas.saveLayer(
    area,
    Paint()
      ..color = Color.fromRGBO(0, 0, 0, over.color.a)
      ..blendMode = over.blendMode,
  );
  draw();
  canvas.restore();
}

List<Paint> inksOf(Color colour, {bool? splits}) {
  Paint plain(Color colour) => Paint()..color = colour;
  final light = _light(colour);
  final more = _more(colour);
  if (more == 0 || !(splits ?? _splits)) return [plain(colour)];
  final half = colour.a * (1 + more) / 2;
  final apart = math.sqrt(math.max(0, half * half - more * colour.a));
  final alphas = [
    for (final way in const [1, -1])
      apart == 0 ? 1 - math.sqrt(1 - colour.a) : half + way * apart,
  ];
  if (light < 0.49) {
    return [for (final alpha in alphas) plain(colour.withValues(alpha: alpha))];
  }
  final share = 0.48 / light;
  double dark(double channel) => (channel * 255 * share).floorToDouble() / 255;
  final under = Color.from(
    alpha: 1,
    red: dark(colour.r),
    green: dark(colour.g),
    blue: dark(colour.b),
  );
  final thin = (light - _light(under)) / 0.48;
  Color rest(double alpha) => Color.from(
    alpha: alpha * thin,
    red: (colour.r - under.r) / thin,
    green: (colour.g - under.g) / thin,
    blue: (colour.b - under.b) / thin,
  );
  return [
    for (final alpha in alphas) ...[
      plain(under.withValues(alpha: alpha)),
      plain(rest(alpha))..blendMode = BlendMode.plus,
    ],
  ];
}
