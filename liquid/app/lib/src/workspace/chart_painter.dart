import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:intl/intl.dart' show NumberFormat;

import '../rust/third_party/liquid_core.dart';
import '../rust/api/database.dart' show roundedNumber;

String chartNumber(NumberFormat numbers, double value) =>
    numbers.format(roundedNumber(number: value, decimals: 2));

class ChartPainter({
  required final List<ChartPoint> points,
  required final ChartKind kind,
  required final List<Color> colors,
  required final TextStyle text,
  required final Color line,
  required final NumberFormat numbers,
}) extends CustomPainter {
  static const _labels = 18.0;
  static const _values = 16.0;

  TextPainter _text(String shown, double width) => TextPainter(
    text: TextSpan(text: shown, style: text),
    maxLines: 1,
    ellipsis: '…',
    textDirection: .ltr,
  )..layout(maxWidth: math.max(0, width));

  void _centered(
    Canvas canvas,
    String shown,
    double x,
    double y,
    double width,
  ) {
    final painter = _text(shown, width);
    painter.paint(canvas, Offset(x - painter.width / 2, y));
  }

  @override
  void paint(Canvas canvas, Size size) {
    switch (kind) {
      case .pie:
        _pie(canvas, size);
      case .bar || .line:
        _axes(canvas, size);
    }
  }

  void _axes(Canvas canvas, Size size) {
    final top = points.map((point) => point.value).fold(0.0, math.max);
    final low = points.map((point) => point.value).fold(0.0, math.min);
    final span = top - low == 0 ? 1.0 : top - low;
    final plot = size.height - _labels - _values;
    final step = size.width / points.length;
    final base = _values + plot * top / span;
    canvas.drawLine(
      Offset(0, base),
      Offset(size.width, base),
      Paint()..color = line,
    );
    double y(double value) => _values + plot * (top - value) / span;
    final path = Path();
    for (final (at, point) in points.indexed) {
      final x = step * at + step / 2;
      if (kind == .bar) {
        final width = math.min(step * 0.7, 64.0);
        final rect = Rect.fromLTRB(
          x - width / 2,
          math.min(y(point.value), base),
          x + width / 2,
          math.max(y(point.value), base),
        );
        canvas.drawRRect(
          .fromRectAndCorners(
            rect,
            topLeft: const .circular(3),
            topRight: const .circular(3),
          ),
          Paint()..color = colors.first,
        );
      } else {
        at == 0
            ? path.moveTo(x, y(point.value))
            : path.lineTo(x, y(point.value));
        canvas.drawCircle(
          Offset(x, y(point.value)),
          3,
          Paint()..color = colors.first,
        );
      }
      _centered(
        canvas,
        chartNumber(numbers, point.value),
        x,
        y(math.max(point.value, 0)) - _values + (kind == .line ? -4 : 2),
        step,
      );
      _centered(canvas, point.label, x, size.height - _labels + 4, step);
    }
    if (kind == .line) {
      canvas.drawPath(
        path,
        Paint()
          ..color = colors.first
          ..style = .stroke
          ..strokeWidth = 2,
      );
    }
  }

  void _pie(Canvas canvas, Size size) {
    final shown = points.where((point) => point.value > 0).toList();
    final sum = shown.fold(0.0, (total, point) => total + point.value);
    if (sum == 0) return;
    final radius = size.height / 2 - 4;
    final center = Offset(radius + 4, size.height / 2);
    var start = -math.pi / 2;
    for (final (at, point) in shown.indexed) {
      final sweep = point.value / sum * 2 * math.pi;
      final color = colors[at % colors.length].withValues(
        alpha: 1 - 0.3 * (at ~/ colors.length % 3),
      );
      canvas.drawArc(
        .fromCircle(center: center, radius: radius),
        start,
        sweep,
        true,
        Paint()..color = color,
      );
      final legend = Offset(center.dx + radius + 24, 8.0 + at * 20);
      if (legend.dy + 14 < size.height) {
        canvas.drawRRect(
          .fromRectAndRadius(
            .fromLTWH(legend.dx, legend.dy + 2, 10, 10),
            const .circular(2),
          ),
          Paint()..color = color,
        );
        _text(
          '${point.label}  ${chartNumber(numbers, point.value)}',
          size.width - legend.dx - 16,
        ).paint(canvas, legend.translate(16, 0));
      }
      start += sweep;
    }
  }

  @override
  bool shouldRepaint(ChartPainter old) =>
      old.points != points || old.kind != kind || old.colors != colors;
}
