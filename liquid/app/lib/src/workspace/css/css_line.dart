import 'dart:math' as math;

import 'package:flutter/painting.dart';

import 'css_ink.dart';

double _bestGap(
  double length,
  double dash,
  double gap, {
  required bool closed,
}) {
  final room = closed ? length : length + gap;
  final few = (room / (dash + gap)).floorToDouble();
  final many = few + 1;
  final least = (length - few * dash) / (closed ? few : few - 1);
  final most = (length - many * dash) / (closed ? many : many - 1);
  return most <= 0 || (least - gap).abs() < (most - gap).abs() ? least : most;
}

List<double>? _pattern(
  double length,
  double width,
  String line, {
  required bool closed,
}) {
  if (line == 'dotted' && width > 3) {
    final each = width * 2;
    final whole = closed ? length : length + width;
    if (whole < each) return [0, each];
    final gap = _bestGap(whole, width, width, closed: closed);
    return [0, gap + width - 0.01];
  }
  final thick = width >= 3;
  final dash = line == 'dotted' ? width : width * (thick ? 2 : 3);
  final gap = line == 'dotted' ? width : width * (thick ? 1 : 2);
  if (length <= dash * 2) return null;
  final pair = 2 * dash + (closed ? 2 * gap : gap);
  if (length <= pair) {
    return [dash * length / pair, gap * length / pair];
  }
  return [dash, _bestGap(length, dash, gap, closed: closed)];
}

void strokePath(
  Canvas canvas,
  AppInk ink,
  Path path,
  Color colour,
  double width,
  String line, {
  bool closed = false,
  double? drawn,
}) {
  final paint = Paint()
    ..color = colour
    ..style = PaintingStyle.stroke
    ..strokeWidth = drawn ?? width;
  if (line != 'dotted' && line != 'dashed') {
    canvas.drawPath(path, paint);
    return;
  }
  if (line == 'dotted' && width > 3) paint.strokeCap = StrokeCap.round;
  for (final metric in path.computeMetrics()) {
    final pattern = _pattern(
      metric.length.truncateToDouble(),
      width,
      line,
      closed: closed,
    );
    final whole = metric.extractPath(0, metric.length);
    canvas.drawPath(
      pattern == null ? whole : ink.dashed(whole, pattern),
      paint,
    );
  }
}

void strokeLine(
  Canvas canvas,
  AppInk ink,
  Offset from,
  Offset to,
  Color colour,
  double width,
  String line,
) {
  final along = to - from;
  final inset = line == 'dotted' && width > 3
      ? along / math.max(along.distance, 1e-6) * (width / 2)
      : Offset.zero;
  final (a, b) = (from + inset, to - inset);
  strokePath(
    canvas,
    ink,
    Path()
      ..moveTo(a.dx, a.dy)
      ..lineTo(b.dx, b.dy),
    colour,
    width,
    line,
  );
}
