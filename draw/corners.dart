import 'dart:io';
import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/widgets.dart';

void main() async {
  WidgetsFlutterBinding.ensureInitialized();
  runApp(const SizedBox());
  await WidgetsBinding.instance.endOfFrame;
  var status = 0;
  for (final direct in [true, false]) {
    final rec = ui.PictureRecorder();
    final canvas = Canvas(rec)..scale(2 * 640 / 600);
    canvas.drawColor(const Color(0xff070b1f), BlendMode.src);
    Path outline(double radius) {
      final oval = Rect.fromCircle(
        center: const Offset(300, 310),
        radius: radius,
      );
      return direct ? (Path()..addOval(oval)) : ovalPath(oval);
    }

    canvas.drawPath(outline(276), Paint()..color = const Color(0xff1c2a66));
    for (final radius in [276.0, 299.0]) {
      canvas.drawPath(
        outline(radius),
        Paint()
          ..style = .stroke
          ..strokeWidth = 1
          ..color = const Color(0x55dfe6ff),
      );
    }
    final picture = rec.endRecording();
    final image = await picture.toImage(1280, 1323);
    final bytes = (await image.toByteData())!;
    int pixel(int x, int y) => bytes.getUint32(4 * (image.width * y + x));
    final corner = pixel(60, 110);
    final center = pixel(640, 661);
    final edge = pixel(640, 23);
    final pass =
        corner == 0x070b1fff && center == 0x1c2a66ff && edge != 0x070b1fff;
    final name = direct ? 'before' : 'after';
    print(
      'probe filter=$name corner=${corner.toRadixString(16)} center=${center.toRadixString(16)} edge=${edge.toRadixString(16)} pass=$pass',
    );
    final png = (await image.toByteData(format: ui.ImageByteFormat.png))!;
    File('outline-$name.png').writeAsBytesSync(png.buffer.asUint8List());
    image.dispose();
    picture.dispose();
    if (!direct && !pass) status = 1;
  }
  exit(status);
}

const _largeRadius = 128.0;

Path ovalPath(Rect oval) {
  if (!Platform.isLinux || oval.longestSide <= 2 * _largeRadius) {
    return Path()..addOval(oval);
  }
  return Path()
    ..arcTo(oval, 0, math.pi, true)
    ..arcTo(oval, math.pi, math.pi, false)
    ..close();
}
