import 'dart:math' as math;
import 'dart:typed_data';
import 'dart:ui';

import 'package:vector_math/vector_math_64.dart' show Matrix4;

final class Upright {
  const Upright.plain([this.scale = 1]) : grow = 1, undo = null, redo = null;

  const Upright._(this.scale, this.grow, this.undo, this.redo);

  factory Upright(Float64List matrix, [double outer = 1]) {
    final [a, b, _, _, c, d, ...] = matrix;
    final area = a * d - b * c;
    if (b.abs() + c.abs() < 1e-6 || area.abs() < 1e-9) {
      final most = math.sqrt(math.max(a * a + b * b, c * c + d * d));
      return Upright.plain(outer * most);
    }
    final (undo, redo) = (Matrix4.identity(), Matrix4.identity());
    redo.setValues(a, b, 0, 0, c, d, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1);
    undo.copyInverse(redo);
    return Upright._(outer, math.sqrt(area.abs()), undo, redo);
  }

  final double scale;
  final double grow;
  final Matrix4? undo;
  final Matrix4? redo;

  bool matches(Upright other) =>
      scale == other.scale && grow == other.grow && redo == other.redo;

  void layer(Canvas canvas, Paint paint, void Function() draw, {Rect? bounds}) {
    canvas.save();
    if (undo case final undo?) canvas.transform(undo.storage);
    canvas
      ..saveLayer(redo == null ? bounds : null, paint)
      ..save();
    if (redo case final redo?) canvas.transform(redo.storage);
    draw();
    canvas
      ..restore()
      ..restore()
      ..restore();
  }
}
