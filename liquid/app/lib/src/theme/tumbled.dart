import 'dart:math' as math;

import 'package:flutter/widgets.dart';

import 'svg_path.dart';

enum TumbledGlyph { library, messages, capabilities, settings, sidebar }

class Tumbled extends StatelessWidget {
  const Tumbled(
    this.glyph, {
    super.key,
    required this.color,
    this.size = 16,
    this.solid = false,
    this.knock,
  });

  final TumbledGlyph glyph;
  final Color color;
  final double size;
  final bool solid;
  final Color? knock;

  @override
  Widget build(BuildContext context) => CustomPaint(
    size: Size.square(size),
    painter: TumbledPainter(glyph, color: color, solid: solid, knock: knock),
  );
}

enum _Ink { body, solidBody, line, knockLine, knockBody }

class _Part {
  const _Part(this.ink, this.path, {this.width = 1.75});

  final _Ink ink;
  final Path path;
  final double width;
}

class _Drawing {
  const _Drawing(this.parts, {this.behind = const [], this.cut});

  final List<_Part> parts;
  final List<_Part> behind;
  final Path? cut;
}

Path _rect(double x, double y, double width, double height, double radius) =>
    Path()..addRRect(
      RRect.fromLTRBR(x, y, x + width, y + height, Radius.circular(radius)),
    );

Path _rotated(Path path, double degrees, Offset about) {
  final matrix = Matrix4.identity()
    ..translateByDouble(about.dx, about.dy, 0, 1)
    ..rotateZ(degrees * math.pi / 180)
    ..translateByDouble(-about.dx, -about.dy, 0, 1);
  return path.transform(matrix.storage);
}

final Map<TumbledGlyph, _Drawing> _drawings = {
  TumbledGlyph.library: () {
    final books = [
      _rect(3.5, 4.5, 4.2, 15, 1.4),
      _rect(7.7, 7.5, 4, 12, 1.4),
      _rotated(_rect(14.3, 7, 3.6, 12.5, 1.4), 12, const Offset(17.9, 19.5)),
    ];
    return _Drawing([
      for (final book in books) _Part(_Ink.body, book),
      for (final book in books) _Part(_Ink.line, book),
      _Part(_Ink.knockLine, svgPath('M7.7 9.2v8.6')),
    ]);
  }(),
  TumbledGlyph.messages: () {
    final back = svgPath(
      'M15.06 9.76C11.93 9.76 9.62 11.73 9.62 14.38S11.93 19 15.06 19C15.6 19 16.15 18.94 16.69 18.8L19 20.09C19.41 20.3 19.82 19.96 19.68 19.55L19.21 17.78C19.96 16.96 20.5 15.74 20.5 14.38C20.5 11.73 18.19 9.76 15.06 9.76Z',
    );
    final front = svgPath(
      'M9.9 3.5C13.58 3.5 16.3 5.82 16.3 8.94S13.58 14.38 9.9 14.38C9.26 14.38 8.62 14.3 7.98 14.14L5.26 15.66C4.78 15.9 4.3 15.5 4.46 15.02L5.02 12.94C4.14 11.98 3.5 10.54 3.5 8.94C3.5 5.82 6.22 3.5 9.9 3.5Z',
    );
    return _Drawing(
      [
        _Part(_Ink.body, front),
        _Part(_Ink.line, front),
        _Part(
          _Ink.knockLine,
          svgPath('M7.34 8.94h.01M9.9 8.94h.01M12.46 8.94h.01'),
          width: 2,
        ),
      ],
      behind: [_Part(_Ink.body, back), _Part(_Ink.line, back)],
      cut: front,
    );
  }(),
  TumbledGlyph.capabilities: () {
    final head = svgPath(
      'M3 5.2A1.8 1.8 0 0 1 4.8 3.4h3.4A1.8 1.8 0 0 1 10 5.2v.3h3.6c3.8 0 6.4 1.6 7.6 5.5-2.1-1.1-4.4-1.7-7.6-1.7H10v.5a1.8 1.8 0 0 1-1.8 1.8H4.8A1.8 1.8 0 0 1 3 9.8Z',
    );
    return _Drawing([
      _Part(_Ink.body, head),
      _Part(_Ink.line, head),
      _Part(_Ink.body, svgPath('M10.6 9.3H14v10.5a1.7 1.7 0 0 1-3.4 0Z')),
      _Part(_Ink.line, svgPath('M10.6 9.3v10.5a1.7 1.7 0 0 0 3.4 0V9.3')),
    ]);
  }(),
  TumbledGlyph.settings: () {
    final gear =
        svgPath(
          'M10 3.5Q10 2.5 11 2.5H13Q14 2.5 14 3.5L14.4 5L16 5.7L17.4 4.9Q18.2 4.4 18.9 5.1L19.9 6.1Q20.6 6.8 20.1 7.6L19.3 9L20 10.6L21.5 11Q22.5 11 22.5 12V14Q22.5 15 21.5 15L20 15.4L19.3 17L20.1 18.4Q20.6 19.2 19.9 19.9L18.9 20.9Q18.2 21.6 17.4 21.1L16 20.3L14.4 21L14 22.5Q14 23.5 13 23.5H11Q10 23.5 10 22.5L9.6 21L8 20.3L6.6 21.1Q5.8 21.6 5.1 20.9L4.1 19.9Q3.4 19.2 3.9 18.4L4.7 17L4 15.4L2.5 15Q1.5 15 1.5 14V12Q1.5 11 2.5 11L4 10.6L4.7 9L3.9 7.6Q3.4 6.8 4.1 6.1L5.1 5.1Q5.8 4.4 6.6 4.9L8 5.7L9.6 5Z',
        ).transform(
          (Matrix4.identity()
                ..translateByDouble(1.2, 0.3, 0, 1)
                ..scaleByDouble(0.9, 0.9, 1, 1))
              .storage,
        );
    final hub = Path()
      ..addOval(Rect.fromCircle(center: const Offset(12, 12), radius: 3.3));
    return _Drawing([
      _Part(_Ink.solidBody, gear),
      _Part(_Ink.line, gear, width: 1.75 * 0.9),
      _Part(_Ink.knockBody, hub),
      _Part(_Ink.line, hub),
    ]);
  }(),
  TumbledGlyph.sidebar: () {
    final frame = _rect(4, 5, 16, 14, 3.2);
    return _Drawing([
      _Part(_Ink.body, frame),
      _Part(_Ink.line, frame),
      _Part(_Ink.line, svgPath('M10 5.5v13')),
    ]);
  }(),
};

class TumbledPainter extends CustomPainter {
  const TumbledPainter(
    this.glyph, {
    required this.color,
    this.solid = false,
    this.knock,
  });

  final TumbledGlyph glyph;
  final Color color;
  final bool solid;
  final Color? knock;

  static const _restBody = 0.16;

  @override
  void paint(Canvas canvas, Size size) {
    final drawing = _drawings[glyph]!;
    canvas
      ..save()
      ..scale(size.width / 24, size.height / 24);
    if (drawing.behind.isNotEmpty) {
      canvas.saveLayer(const Rect.fromLTWH(-2, -2, 28, 28), Paint());
      for (final part in drawing.behind) {
        _draw(canvas, part);
      }
      final cut = drawing.cut!;
      canvas
        ..drawPath(cut, Paint()..blendMode = BlendMode.clear)
        ..drawPath(
          cut,
          Paint()
            ..blendMode = BlendMode.clear
            ..style = PaintingStyle.stroke
            ..strokeWidth = 4.25
            ..strokeJoin = StrokeJoin.round,
        )
        ..restore();
    }
    for (final part in drawing.parts) {
      _draw(canvas, part);
    }
    canvas.restore();
  }

  void _draw(Canvas canvas, _Part part) {
    final knocked = solid ? (knock ?? color) : color;
    final body = solid ? 1.0 : _restBody;
    final paint = switch (part.ink) {
      _Ink.body => Paint()..color = color.withValues(alpha: color.a * body),
      _Ink.solidBody when !solid => null,
      _Ink.solidBody => Paint()..color = color,
      _Ink.knockBody =>
        Paint()..color = knocked.withValues(alpha: knocked.a * body),
      _Ink.line || _Ink.knockLine =>
        Paint()
          ..color = part.ink == _Ink.knockLine ? knocked : color
          ..style = PaintingStyle.stroke
          ..strokeWidth = part.width
          ..strokeCap = StrokeCap.round
          ..strokeJoin = StrokeJoin.round,
    };
    if (paint != null) canvas.drawPath(part.path, paint);
  }

  @override
  bool shouldRepaint(TumbledPainter old) =>
      old.glyph != glyph ||
      old.color != color ||
      old.solid != solid ||
      old.knock != knock;
}
