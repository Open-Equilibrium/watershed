import 'package:flutter/widgets.dart';

import 'glass.dart';
import 'smooth_icon.dart';
import 'tokens.g.dart';

class const LiquidMark({super.key, final double size = 18})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) =>
      SmoothIcon(size: .square(size), painter: const _MarkPainter());
}

class const _MarkPainter() extends CustomPainter {
  static const _square = Rect.fromLTWH(0, 0, 100, 100);

  @override
  void paint(Canvas canvas, Size size) {
    canvas
      ..scale(size.width / 100, size.height / 100)
      ..save()
      ..clipRRect(.fromRectAndRadius(_square, const .circular(23)));
    _lights(canvas, 8);
    canvas.restore();
    const ws = WsPalette.dark;
    const pane = Rect.fromLTWH(17.25, 17.25, 65.5, 65.5);
    canvas
      ..save()
      ..clipRRect(.fromRectAndRadius(pane, const .circular(18.75)))
      ..saveLayer(pane, Paint()..colorFilter = saturation(ws.glassSaturation));
    _lights(canvas, 9.3);
    canvas
      ..restore()
      ..drawRect(pane, Paint()..color = ws.glass)
      ..drawRect(
        const .fromLTWH(17.25, 17.25, 65.5, 1.2),
        Paint()..color = ws.glassSpec,
      )
      ..restore()
      ..drawRRect(
        .fromRectAndRadius(pane.deflate(.6), const .circular(18.15)),
        Paint()
          ..color = ws.rimTide
          ..style = .stroke
          ..strokeWidth = 1.2,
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

  void _lights(Canvas canvas, double blur) {
    canvas.drawRect(
      _square,
      Paint()
        ..shader = const LinearGradient(
          begin: .topLeft,
          end: .bottomRight,
          colors: [Color(0xFF0B1A3A), Color(0xFF050914)],
        ).createShader(_square),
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
          ..maskFilter = .blur(.normal, blur),
      );
    }
  }

  @override
  bool shouldRepaint(_MarkPainter old) => false;
}
