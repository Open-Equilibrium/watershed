import 'dart:math' as math;
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/painting.dart';

sealed class ImageMark {
  const ImageMark(this.color);

  final Color color;

  void paint(Canvas canvas, Size image);

  bool covers(Offset at);
}

Paint _line(Color color, double width) => Paint()
  ..color = color
  ..strokeWidth = width
  ..style = PaintingStyle.stroke
  ..strokeCap = StrokeCap.round
  ..strokeJoin = StrokeJoin.round;

class DrawnLine extends ImageMark {
  const DrawnLine(super.color, this.width, this.points);

  final double width;
  final List<Offset> points;

  @override
  void paint(Canvas canvas, Size image) {
    final path = Path()..moveTo(points.first.dx, points.first.dy);
    for (var at = 1; at < points.length - 1; at++) {
      final middle = (points[at] + points[at + 1]) / 2;
      path.quadraticBezierTo(
        points[at].dx,
        points[at].dy,
        middle.dx,
        middle.dy,
      );
    }
    path.lineTo(points.last.dx, points.last.dy);
    canvas.drawPath(path, _line(color, width));
  }

  @override
  bool covers(Offset at) => points
      .fold(
        Rect.fromPoints(points.first, points.first),
        (box, point) => box.expandToInclude(Rect.fromPoints(point, point)),
      )
      .inflate(width / 2)
      .contains(at);
}

class DrawnArrow extends ImageMark {
  const DrawnArrow(super.color, this.width, this.from, this.to);

  final double width;
  final Offset from;
  final Offset to;

  bool get tooShort => (to - from).distance < width;

  @override
  void paint(Canvas canvas, Size image) {
    if (tooShort) return;
    final along = to - from;
    final head = math.min(width * 4.5, along.distance * 0.65);
    Offset barb(double turn) =>
        to - Offset.fromDirection(along.direction + turn, head);
    final left = barb(-math.pi / 7);
    final right = barb(math.pi / 7);
    canvas.drawPath(
      Path()
        ..moveTo(from.dx, from.dy)
        ..lineTo(to.dx, to.dy)
        ..moveTo(left.dx, left.dy)
        ..lineTo(to.dx, to.dy)
        ..lineTo(right.dx, right.dy),
      _line(color, width),
    );
  }

  @override
  bool covers(Offset at) {
    final along = to - from;
    final offset = at - from;
    final share =
        ((offset.dx * along.dx + offset.dy * along.dy) / along.distanceSquared)
            .clamp(0.0, 1.0);
    return (from + along * share - at).distance <= width * 1.5;
  }
}

class DrawnText extends ImageMark {
  const DrawnText(super.color, this.outline, this.text, this.size, this.box);

  factory DrawnText.at(
    Offset anchor,
    String text, {
    required Color color,
    required Color outline,
    required double size,
    required Size image,
  }) {
    Size measure(double size) {
      final painter = _painter(text, size, Paint());
      final measured = painter.size;
      painter.dispose();
      return measured;
    }

    final wanted = measure(size);
    final scale = [
      1.0,
      image.width / wanted.width,
      image.height / wanted.height,
    ].reduce(math.min);
    final fitted = scale == 1 ? wanted : measure(size * scale);
    return DrawnText(
      color,
      outline,
      text,
      size * scale,
      Offset(
            anchor.dx.clamp(0.0, math.max(0.0, image.width - fitted.width)),
            anchor.dy.clamp(0.0, math.max(0.0, image.height - fitted.height)),
          ) &
          fitted,
    );
  }

  final Color outline;
  final String text;
  final double size;
  final Rect box;

  static TextPainter _painter(String text, double size, Paint paint) =>
      TextPainter(
        text: TextSpan(
          text: text,
          style: TextStyle(
            fontSize: size,
            fontWeight: FontWeight.w600,
            foreground: paint,
          ),
        ),
        textDirection: TextDirection.ltr,
        maxLines: 1,
      )..layout();

  @override
  void paint(Canvas canvas, Size image) {
    for (final paint in [_line(outline, size / 7), Paint()..color = color]) {
      _painter(text, size, paint)
        ..paint(canvas, box.topLeft)
        ..dispose();
    }
  }

  @override
  bool covers(Offset at) => box.contains(at);
}

String drawnName(String name) {
  final dot = name.lastIndexOf('.');
  return '${dot > 0 ? name.substring(0, dot) : name}.png';
}

Future<Uint8List> drawOn(ui.Image image, List<ImageMark> marks) async {
  final size = Size(image.width.toDouble(), image.height.toDouble());
  final recorder = ui.PictureRecorder();
  final canvas = Canvas(recorder)..drawImage(image, Offset.zero, Paint());
  for (final mark in marks) {
    mark.paint(canvas, size);
  }
  final picture = recorder.endRecording();
  final drawn = await picture.toImage(image.width, image.height);
  picture.dispose();
  try {
    final bytes = await drawn.toByteData(format: ui.ImageByteFormat.png);
    return bytes!.buffer.asUint8List();
  } finally {
    drawn.dispose();
  }
}
