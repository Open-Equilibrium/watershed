import 'dart:math' as math;
import 'dart:ui';

double _distance(Color colour, double from) {
  num square(double part) => math.pow((part - from) * 255, 2);
  return (square(colour.r) + square(colour.g) + square(colour.b)).toDouble();
}

Color _towards(Color colour, double by) {
  final most = math.max(colour.r, math.max(colour.g, colour.b));
  if (most == 0) {
    final grey = by.clamp(0.0, 1.0);
    return colour.withValues(red: grey, green: grey, blue: grey);
  }
  final scale = (most + by).clamp(0.0, 1.0) / most;
  double part(double value) =>
      (value * scale * 256).floor().clamp(0, 255) / 255;
  return colour.withValues(
    red: part(colour.r),
    green: part(colour.g),
    blue: part(colour.b),
  );
}

const _step = 0.33;
const _dark = 3.0 * 32 * 32;
const _light = 3.0 * 20 * 20;

({Color light, Color dark}) edges(Color colour) {
  if (_distance(colour, 0) <= _dark) {
    final raised = _towards(colour, _step);
    return (light: _towards(raised, _step), dark: raised);
  }
  final pale = _distance(colour, 1) <= _light;
  return (
    light: pale ? colour : _towards(colour, _step),
    dark: _towards(colour, -_step),
  );
}

Color sunken(Color colour, int side, {required bool inwards}) {
  final shades = edges(colour);
  return (side < 2) == inwards ? shades.dark : shades.light;
}
