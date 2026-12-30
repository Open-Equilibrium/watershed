import 'dart:math' as math;

import 'package:flutter/material.dart';

class const BarSegment(final int value, final Color color);

class const SegmentBar({
  super.key,
  required final List<BarSegment> segments,
  final double height = 3,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => SizedBox(
    height: height,
    child: CustomPaint(
      painter: _SegmentPainter([
        for (final segment in segments)
          if (segment.value > 0) segment,
      ]),
    ),
  );
}

class _SegmentPainter(final List<BarSegment> segments) extends CustomPainter {
  static const _gap = 2.0;

  @override
  void paint(Canvas canvas, Size size) {
    final total = segments.fold(0, (sum, segment) => sum + segment.value);
    if (total == 0) return;
    final room = size.width - _gap * (segments.length - 1);
    var left = 0.0;
    for (final segment in segments) {
      final width = math.max(2.0, room * segment.value / total);
      final rect = RRect.fromRectAndRadius(
        .fromLTWH(left, 0, width, size.height),
        .circular(math.min(1.5, size.height / 2)),
      );
      canvas.drawRRect(rect, Paint()..color = segment.color);
      left += width + _gap;
    }
  }

  @override
  bool shouldRepaint(_SegmentPainter old) => true;
}
