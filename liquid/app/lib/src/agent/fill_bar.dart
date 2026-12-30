import 'package:flutter/material.dart';

import '../theme/theme.dart';

class const FillBar({
  super.key,
  required final double? fraction,
  final double? tick,
  final Color? fill,
  final Color? mark,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => SizedBox(
    height: 9,
    child: CustomPaint(
      painter: _FillPainter(
        fraction: fraction,
        tick: tick,
        track: context.ws.borderStrong,
        fill: fill ?? context.ws.textFaint,
        mark: mark ?? context.ws.textMuted,
      ),
    ),
  );
}

class _FillPainter({
  required final double? fraction,
  required final double? tick,
  required final Color track,
  required final Color fill,
  required final Color mark,
}) extends CustomPainter {
  @override
  void paint(Canvas canvas, Size size) {
    final bar = Rect.fromLTWH(0, (size.height - 3) / 2, size.width, 3);
    final radius = const Radius.circular(2);
    canvas.drawRRect(.fromRectAndRadius(bar, radius), Paint()..color = track);
    final used = fraction;
    if (used != null) {
      canvas.drawRRect(
        .fromRectAndRadius(
          .fromLTWH(bar.left, bar.top, size.width * used.clamp(0, 1), 3),
          radius,
        ),
        Paint()..color = fill,
      );
    }
    final at = tick;
    if (at != null) {
      canvas.drawRect(
        .fromLTWH(size.width * at.clamp(0, 1), 0, 1, size.height),
        Paint()..color = mark,
      );
    }
  }

  @override
  bool shouldRepaint(_FillPainter old) =>
      old.fraction != fraction ||
      old.tick != tick ||
      old.track != track ||
      old.fill != fill ||
      old.mark != mark;
}
