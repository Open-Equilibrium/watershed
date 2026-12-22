import 'dart:math' as math;
import 'dart:ui';

final class Reach {
  double _left = double.infinity;
  double _top = double.infinity;
  double _right = double.negativeInfinity;
  double _bottom = double.negativeInfinity;

  Rect get box =>
      _left <= _right ? Rect.fromLTRB(_left, _top, _right, _bottom) : Rect.zero;

  void _take(double x, double y) {
    _left = math.min(_left, x);
    _top = math.min(_top, y);
    _right = math.max(_right, x);
    _bottom = math.max(_bottom, y);
  }

  void curve(List<Offset> points) {
    _take(points.first.dx, points.first.dy);
    _take(points.last.dx, points.last.dy);
    if (points.length < 3) return;
    for (final t in [
      ..._turns([for (final point in points) point.dx]),
      ..._turns([for (final point in points) point.dy]),
    ]) {
      if (t <= 0 || t >= 1) continue;
      var left = points;
      while (left.length > 1) {
        left = [
          for (var i = 1; i < left.length; i++)
            left[i - 1] * (1 - t) + left[i] * t,
        ];
      }
      _take(left.single.dx, left.single.dy);
    }
  }

  void arc(
    Offset from,
    Offset to,
    Offset radii,
    double degrees, {
    required bool large,
    required bool sweep,
  }) {
    curve([from, to]);
    var (rx, ry) = (radii.dx.abs(), radii.dy.abs());
    if (rx == 0 || ry == 0 || from == to) return;
    final turn = degrees * math.pi / 180;
    final (cos, sin) = (math.cos(turn), math.sin(turn));
    final half = (from - to) / 2;
    final x = cos * half.dx + sin * half.dy;
    final y = cos * half.dy - sin * half.dx;
    final span = x * x / (rx * rx) + y * y / (ry * ry);
    if (span > 1) {
      rx *= math.sqrt(span);
      ry *= math.sqrt(span);
    }
    final away =
        math.sqrt(math.max(0, 1 / math.min(span, 1) - 1)) *
        (large == sweep ? -1 : 1);
    final (cx, cy) = (away * rx * y / ry, -away * ry * x / rx);
    final start = math.atan2((y - cy) / ry, (x - cx) / rx);
    var swept = math.atan2((-y - cy) / ry, (-x - cx) / rx) - start;
    if (sweep && swept < 0) swept += 2 * math.pi;
    if (!sweep && swept > 0) swept -= 2 * math.pi;
    final middle =
        (from + to) / 2 + Offset(cos * cx - sin * cy, sin * cx + cos * cy);
    final across = math.atan2(-ry * sin, rx * cos);
    final down = math.atan2(ry * cos, rx * sin);
    for (final angle in [across, across + math.pi, down, down + math.pi]) {
      final past = (sweep ? angle - start : start - angle) % (2 * math.pi);
      if (past > swept.abs()) continue;
      final (px, py) = (rx * math.cos(angle), ry * math.sin(angle));
      _take(middle.dx + cos * px - sin * py, middle.dy + sin * px + cos * py);
    }
  }
}

List<double> _turns(List<double> p) {
  if (p.length == 3) {
    final bend = p[0] - 2 * p[1] + p[2];
    return bend == 0 ? const [] : [(p[0] - p[1]) / bend];
  }
  final a = p[3] - 3 * p[2] + 3 * p[1] - p[0];
  final b = 2 * (p[2] - 2 * p[1] + p[0]);
  final c = p[1] - p[0];
  final under = b * b - 4 * a * c;
  if (under < 0) return const [];
  final q = -(b + (b < 0 ? -1 : 1) * math.sqrt(under)) / 2;
  return [if (a != 0) q / a, if (q != 0) c / q];
}
