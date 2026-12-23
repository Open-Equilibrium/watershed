import 'package:flutter/widgets.dart';

class const LiquidMark({super.key, final double size = 18})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) =>
      CustomPaint(size: .square(size), painter: const _MarkPainter());
}

class const _MarkPainter() extends CustomPainter {
  @override
  void paint(Canvas canvas, Size size) {
    canvas.scale(size.width / 100, size.height / 100);
    const square = Rect.fromLTWH(0, 0, 100, 100);
    canvas
      ..save()
      ..clipRRect(.fromRectAndRadius(square, const .circular(23)))
      ..drawRect(
        square,
        Paint()
          ..shader = const LinearGradient(
            begin: .topLeft,
            end: .bottomRight,
            colors: [Color(0xFF0B1A3A), Color(0xFF050914)],
          ).createShader(square),
      );
    for (final (center, color) in [
      (const Offset(66, 34), const Color(0x7322D3EE)),
      (const Offset(34, 70), const Color(0x808B5CF6)),
    ]) {
      canvas.drawCircle(
        center,
        24,
        Paint()
          ..color = color
          ..maskFilter = const .blur(.normal, 8),
      );
    }
    canvas.restore();
    const tile = Rect.fromLTWH(18, 18, 64, 64);
    final glass = RRect.fromRectAndRadius(tile, const .circular(18));
    canvas
      ..drawRRect(
        glass,
        Paint()
          ..shader = const LinearGradient(
            begin: .topCenter,
            end: .bottomCenter,
            colors: [Color(0x59FFFFFF), Color(0x0FFFFFFF)],
          ).createShader(tile),
      )
      ..drawRRect(
        glass,
        Paint()
          ..color = const Color(0x59FFFFFF)
          ..style = .stroke
          ..strokeWidth = 1.5,
      )
      ..drawPath(
        Path()
          ..moveTo(40, 30)
          ..lineTo(40, 66)
          ..lineTo(62, 66),
        Paint()
          ..color = const Color(0xFFFFFFFF)
          ..style = .stroke
          ..strokeWidth = 9
          ..strokeCap = .round
          ..strokeJoin = .round,
      );
  }

  @override
  bool shouldRepaint(_MarkPainter old) => false;
}
