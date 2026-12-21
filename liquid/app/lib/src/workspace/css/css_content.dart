import 'dart:math' as math;

import 'package:flutter/painting.dart';

import 'css_background.dart';
import 'css_border.dart';
import 'css_box.dart';
import 'css_decor.dart';
import 'css_ink.dart';
import 'css_line.dart';
import 'css_measure.dart';
import 'css_replaced.dart';
import 'css_svg.dart';
import 'css_value.dart';

final class ContentPainter {
  ContentPainter(this.measure);

  final BoxMeasure measure;

  AppInk get ink => measure.ink;

  void content(Canvas canvas, Offset at, Box box) {
    if (box.isText) {
      if (box.painter case final painter?) {
        decorateText(canvas, ink, at, box, painter, over: false);
        painter.paint(canvas, at);
        decorateText(canvas, ink, at, box, painter, over: true);
      }
      return;
    }
    if (paintsOf(box.style) > 0) paintDecor(canvas, ink, at, box);
    if (box.style.clipsText) _inkedBackground(canvas, at, box);
    final space = box.contentRect.shift(at);
    switch (box.tag) {
      case 'svg':
        SvgPainter(box, ink).paint(canvas, space);
      case 'img':
        _image(canvas, space, at, box);
      case 'canvas':
        if (box.drawing case (final picture, final isolated)) {
          canvas
            ..save()
            ..clipRRect(innerShape(box, at))
            ..translate(space.left, space.top);
          if (isolated) canvas.saveLayer(null, Paint());
          canvas.drawPicture(picture);
          if (isolated) canvas.restore();
          canvas.restore();
        }
      case 'progress' || 'meter':
        final most = number(box.props['max'], 1);
        final share = (number(box.props['value']) / most).clamp(0.0, 1.0);
        final accent = colourOf(box.style.map['accent-color']);
        canvas
          ..save()
          ..clipRRect(innerShape(box, at))
          ..drawRect(
            space.topLeft & Size(space.width * share, space.height),
            Paint()..color = accent ?? box.style.colour,
          )
          ..restore();
    }
    if (box.style.display == 'list-item') _marker(canvas, at, box);
  }

  void _image(Canvas canvas, Rect space, Offset at, Box box) {
    final fit = box.style.str('object-fit', 'fill');
    canvas
      ..save()
      ..clipRRect(innerShape(box, at));
    if (box.children.firstOrNull case final drawing?) {
      final size = measure.natural(drawing) ?? space.size;
      final placed = fitted(space, size, fit, box);
      SvgPainter(drawing, ink).paint(canvas, placed);
    } else if (ink.images('${box.props['src']}') case final image?) {
      final size = Size(image.width.toDouble(), image.height.toDouble());
      canvas.drawImageRect(
        image,
        Offset.zero & size,
        fitted(space, size, fit, box),
        Paint()..filterQuality = FilterQuality.medium,
      );
    }
    canvas.restore();
  }

  void _inkedBackground(Canvas canvas, Offset at, Box box) {
    canvas.saveLayer(null, Paint());
    final start = box.global;
    for (final text in box.all.where((child) => child.isText)) {
      final painter = text.inked ??= measure.painterOf(text, black: true);
      if (text.holes.isNotEmpty) painter.setPlaceholderDimensions(text.holes);
      painter
        ..layout(minWidth: text.size.width, maxWidth: text.size.width)
        ..paint(canvas, at + text.global - start);
    }
    canvas.saveLayer(null, Paint()..blendMode = BlendMode.srcIn);
    final rect = at & box.size;
    paintBackground(canvas, rect, box.style.shape(rect), box, ink);
    canvas
      ..restore()
      ..restore();
  }

  void _marker(Canvas canvas, Offset at, Box box) {
    final kind = box.style.str('list-style-type', 'disc');
    if (kind == 'none') return;
    final style = box.style;
    final middle = (style.lineHeight ?? 1.2) * style.fontSize / 2;
    if (kind == 'decimal') {
      final painter = TextPainter(
        text: TextSpan(text: '${box.number}.', style: style.text(ink.fonts)),
        textDirection: TextDirection.ltr,
      )..layout();
      painter
        ..paint(canvas, at + Offset(-painter.width - 6, 0))
        ..dispose();
      return;
    }
    final centre = at + Offset(-14, middle);
    final radius = style.fontSize * 0.17;
    final paint = Paint()..color = style.colour;
    if (kind == 'square') {
      canvas.drawRect(Rect.fromCircle(center: centre, radius: radius), paint);
    } else {
      if (kind == 'circle') paint.style = PaintingStyle.stroke;
      canvas.drawCircle(centre, radius, paint);
    }
  }

  void bars(Canvas canvas, Offset at, Box box) {
    final style = box.style;
    if (style.str('scrollbar-width') == 'none') return;
    final range = box.scrollRange;
    final inner = box.inner.shift(at);
    final paint = Paint()..color = style.colour.withValues(alpha: 0.3);
    void bar(Rect thumb) => canvas.drawRRect(
      RRect.fromRectAndRadius(thumb, const Radius.circular(3)),
      paint,
    );
    if (style.scrollsY && range.height > 0.5) {
      final share = inner.height / (inner.height + range.height);
      final length = math.max(20.0, inner.height * share - 4);
      final room = inner.height - 4 - length;
      final top = inner.top + 2 + room * box.scroll.dy / range.height;
      bar(Rect.fromLTWH(inner.right - 7, top, 5, length));
    }
    if (style.scrollsX && range.width > 0.5) {
      final share = inner.width / (inner.width + range.width);
      final length = math.max(20.0, inner.width * share - 4);
      final room = inner.width - 4 - length;
      final left = inner.left + 2 + room * box.scroll.dx / range.width;
      bar(Rect.fromLTWH(left, inner.bottom - 7, length, 5));
    }
  }
}
