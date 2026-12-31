import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';

class const SmoothIcon({
  super.key,
  required final Size size,
  required final CustomPainter painter,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => CustomPaint(
    size: size,
    painter: defaultTargetPlatform == .linux ? _Layer(painter) : painter,
  );
}

class const _Layer(final CustomPainter icon) extends CustomPainter {
  static final _paint = Paint()
    ..colorFilter = const ColorFilter.mode(Color(0xFFFFFFFF), .modulate);

  @override
  void paint(Canvas canvas, Size size) {
    canvas.saveLayer((Offset.zero & size).inflate(2), _paint);
    icon.paint(canvas, size);
    canvas.restore();
  }

  @override
  bool shouldRepaint(_Layer old) =>
      icon.runtimeType != old.icon.runtimeType || icon.shouldRepaint(old.icon);
}
