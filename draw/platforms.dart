import 'dart:io';
import 'dart:ui' as ui;

import 'package:flutter/widgets.dart';

void main() async {
  WidgetsFlutterBinding.ensureInitialized();
  runApp(const SizedBox());
  await WidgetsBinding.instance.endOfFrame;
  final samples = <ui.Image>[];
  final report = StringBuffer();
  for (final (width, height, radius) in [
    (436.8, 436.8, 218.4),
    (436.0, 436.0, 218.0),
    (502.0, 502.0, 251.0),
    (600.0, 600.0, 300.0),
    (406.0, 406.0, 203.0),
    (384.0, 384.0, 192.0),
    (368.5, 368.5, 184.25),
    (368.0, 368.0, 184.0),
    (280.75, 280.75, 140.375),
    (900.75, 640.25, 32.0),
    (436.8, 436.8, 64.0),
    (760.0, 500.0, 24.0),
    (900.0, 640.0, 32.0),
    (220.0, 220.0, 110.0),
    (350.0, 350.0, 175.0),
    (100.0, 100.0, 50.0),
  ]) {
    final rect = Rect.fromLTWH(10.0, 10.0, width, height);
    final box = RRect.fromRectAndRadius(rect, Radius.circular(radius));
    for (final kind in [
      'direct',
      'gradient',
      'ring',
      'oval',
      'arc',
      'glass',
      'mask',
      'clip',
      'bezier',
    ]) {
      final recorder = ui.PictureRecorder();
      final canvas = Canvas(recorder)..scale(2);
      final paint = Paint()..color = const Color(0xffffffff);
      if (kind == 'gradient' || kind == 'mask')
        paint.shader = ui.Gradient.radial(rect.center, radius, [
          const Color(0xff0000ff),
          const Color(0xffffffff),
        ]);
      if (kind == 'mask') canvas.saveLayer(rect, Paint());
      if (kind == 'glass')
        canvas.clipPath(
          Path()
            ..fillType = PathFillType.evenOdd
            ..addRect(rect.inflate(10))
            ..addRRect(box.deflate(8)),
        );
      if (kind == 'ring') {
        canvas.drawDRRect(box, box.deflate(8), paint);
      } else if (kind == 'clip') {
        canvas.clipRRect(box);
        canvas.drawRect(rect, paint);
      } else if (kind == 'oval') {
        canvas.drawOval(rect, paint);
      } else if (kind == 'arc' || kind == 'bezier') {
        final p = Path()..moveTo(rect.center.dx, rect.top);
        if (kind == 'arc') {
          for (final point in [
            rect.centerRight,
            rect.bottomCenter,
            rect.centerLeft,
            rect.topCenter,
          ]) {
            p.arcToPoint(point, radius: Radius.circular(width / 2));
          }
        } else {
          final r = width / 2;
          const k = 0.55228475;
          p
            ..relativeCubicTo(k * r, 0, r, (1 - k) * r, r, r)
            ..relativeCubicTo(0, k * r, -(1 - k) * r, r, -r, r)
            ..relativeCubicTo(-k * r, 0, -r, -(1 - k) * r, -r, -r)
            ..relativeCubicTo(0, -k * r, (1 - k) * r, -r, r, -r);
        }
        canvas.drawPath(p..close(), paint);
      } else {
        canvas.drawRRect(box, paint);
      }
      if (kind == 'mask') canvas.restore();
      final picture = recorder.endRecording();
      final image = await picture.toImage(
        (2 * rect.right + 20).ceil(),
        (2 * rect.bottom + 20).ceil(),
      );
      final bytes = (await image.toByteData())!;
      int alpha(Offset at) => bytes.getUint8(
        4 * ((at.dy * 2).floor() * image.width + (at.dx * 2).floor()) + 3,
      );
      final corners = [
        for (final start in [
          rect.topLeft,
          rect.topRight,
          rect.bottomLeft,
          rect.bottomRight,
        ])
          alpha(
            start +
                Offset(
                  (start.dx < rect.center.dx ? 1 : -1) * radius * .1,
                  (start.dy < rect.center.dy ? 1 : -1) * radius * .1,
                ),
          ),
      ];
      final line =
          'probe width=$width r=$radius $kind corners=$corners edge=${alpha(rect.topCenter + const Offset(0, 3))} center=${alpha(rect.center)}';
      print(line);
      report.writeln(line);
      if (width == 436.8 &&
          radius == 218.4 &&
          ['direct', 'ring', 'arc', 'bezier'].contains(kind)) {
        samples.add(image.clone());
      }
      image.dispose();
      picture.dispose();
    }
  }
  if (Platform.isWindows) {
    File('result.txt').writeAsStringSync(report.toString());
    for (final (i, image) in samples.indexed) {
      final bytes = (await image.toByteData(format: ui.ImageByteFormat.png))!;
      File('sample-$i.png').writeAsBytesSync(bytes.buffer.asUint8List());
    }
    exit(0);
  }
  runApp(
    ColoredBox(
      color: const Color(0xff14345a),
      child: Column(
        children: [
          for (final index in [0, 2])
            Expanded(
              child: Row(
                textDirection: TextDirection.ltr,
                children: [
                  for (final image in samples.skip(index).take(2))
                    Expanded(
                      child: RawImage(image: image, fit: BoxFit.contain),
                    ),
                ],
              ),
            ),
        ],
      ),
    ),
  );
  await WidgetsBinding.instance.endOfFrame;
  print('drawn samples');
}
