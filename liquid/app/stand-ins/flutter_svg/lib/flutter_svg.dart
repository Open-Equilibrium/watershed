import 'dart:ui' show Picture;

import 'package:flutter/widgets.dart';
import 'package:path_parsing/path_parsing.dart';

typedef PictureInfo = ({Size size, Picture picture});

final _form = RegExp(
  'preserveAspectRatio="([^"]+)" viewBox="([^"]+)" >'
  r'<path fill="rgb\((\d+),(\d+),(\d+)\)" d="([^"]*)">',
);

class const SvgPicture.string(
  final String source, {
  super.key,
  required final double width,
  required final double height,
  required final BoxFit fit,
  required final Alignment alignment,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => CustomPaint(
    size: Size(width, height),
    painter: _PathPainter(source, fit, alignment),
  );
}

class _PathPainter(
  final String source,
  final BoxFit fit,
  final Alignment alignment,
) extends CustomPainter {
  late final RegExpMatch _svg = _form.firstMatch(source)!;
  late final Path _path = _parsed(_svg[6]!);

  @override
  void paint(Canvas canvas, Size size) {
    final [left, top, width, height] = [
      for (final part in _svg[2]!.split(' ')) double.parse(part),
    ];
    final (x, y) = (size.width / width, size.height / height);
    final scale = fit == .contain ? (x < y ? x : y) : (x > y ? x : y);
    final (across, down) = fit == .fill ? (x, y) : (scale, scale);
    final shift = alignment.alongOffset(
      Offset(size.width - width * across, size.height - height * down),
    );
    canvas
      ..save()
      ..clipRect(Offset.zero & size)
      ..translate(shift.dx, shift.dy)
      ..scale(across, down)
      ..translate(-left, -top)
      ..drawPath(
        _path,
        Paint()
          ..color = .fromARGB(
            255,
            int.parse(_svg[3]!),
            int.parse(_svg[4]!),
            int.parse(_svg[5]!),
          ),
      )
      ..restore();
  }

  @override
  bool shouldRepaint(_PathPainter old) =>
      old.source != source || old.fit != fit || old.alignment != alignment;
}

Path _parsed(String data) {
  final path = Path();
  writeSvgPathDataToPath(data, _PathWriter(path));
  return path;
}

class _PathWriter(final Path path) extends PathProxy {
  @override
  void moveTo(double x, double y) => path.moveTo(x, y);

  @override
  void lineTo(double x, double y) => path.lineTo(x, y);

  @override
  void cubicTo(double a, double b, double c, double d, double x, double y) =>
      path.cubicTo(a, b, c, d, x, y);

  @override
  void close() => path.close();
}
