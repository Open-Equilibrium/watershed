import 'dart:io';
import 'dart:math' as math;
import 'dart:ui';

const largeRadius = 128.0;
bool largeOval(double diameter) =>
    Platform.isLinux && diameter > 2 * largeRadius;

Path ovalPath(Rect oval) {
  if (!largeOval(oval.longestSide)) return Path()..addOval(oval);
  return Path()
    ..arcTo(oval, 0, math.pi, true)
    ..arcTo(oval, math.pi, math.pi, false)
    ..close();
}
