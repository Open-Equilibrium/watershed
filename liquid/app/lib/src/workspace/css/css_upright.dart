import 'dart:math' as math;
import 'dart:typed_data';
import 'dart:ui';

import 'package:vector_math/vector_math_64.dart' show Matrix4;

const _blurStep = 64.0;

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

  void even(Canvas canvas, Paint paint, Rect place, void Function() draw) {
    final m = canvas.getTransform();
    final (across, down) = (m[0], m[5]);
    if (redo != null || across <= 0 || down <= 0) {
      return layer(canvas, paint, draw);
    }
    final left = (place.left * across + m[12]).floorToDouble();
    final top = (place.top * down + m[13]).floorToDouble();
    double stepped(double length) => (length / _blurStep).ceil() * _blurStep;
    final right = left + stepped(place.right * across + m[12] - left);
    final bottom = top + stepped(place.bottom * down + m[13] - top);
    Rect at(double x, double y, double width, double height) => Rect.fromLTWH(
      (x - m[12]) / across,
      (y - m[13]) / down,
      width / across,
      height / down,
    );
    final corner = Paint()..color = const Color(0x01000000);
    layer(canvas, paint, bounds: at(left, top, right - left, bottom - top), () {
      canvas
        ..drawRect(at(left, top, 1, 1), corner)
        ..drawRect(at(right - 1, bottom - 1, 1, 1), corner);
      draw();
    });
  }
}
