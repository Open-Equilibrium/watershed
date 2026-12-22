import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/painting.dart';

import 'css_background.dart';
import 'css_border.dart';
import 'css_box.dart';
import 'css_control.dart';
import 'css_decor.dart';
import 'css_ink.dart';
import 'css_kinds.dart';
import 'css_marker.dart';
import 'css_measure.dart';
import 'css_native.dart';
import 'css_replaced.dart';
import 'css_shadow.dart';
import 'css_svg.dart';
import 'css_table_border.dart';
import 'css_text.dart';

final class ContentPainter {
  ContentPainter(this.measure);

  final BoxMeasure measure;

  late final _words = TextInk(measure.shaper);

  AppInk get ink => measure.ink;

  void outline(Canvas canvas, Offset at, Box box) => box.isText
      ? _words.outlines(canvas, at, box)
      : paintOutline(canvas, ink, _snapped(at, box, box.rect), box);

  Rect _snapped(Offset at, Box box, Rect rect) =>
      ink.snap(rect.shift(at), box.global - at);

  void _behind(Canvas canvas, Offset at, Box box) {
    final area = _snapped(at, box, box.rect);
    paintBehind(box.cell!, (part, rect) {
      final whole = _snapped(at, box, rect);
      canvas
        ..save()
        ..clipRect(area);
      paintBackground(canvas, whole, part.style.shape(whole), part, ink);
      canvas.restore();
    });
  }

  void grid(Canvas canvas, Offset at, Box table) {
    if (table.grid!.collapsed) paintGrid(canvas, ink, at, table.grid!);
  }

  void back(Canvas canvas, Offset at, Box box) {
    if (box.cell != null) _behind(canvas, at, box);
    if (box.parent?.grid != null && box.tabled?['caption'] == null ||
        box.tabled?['row'] == true) {
      return drawOuterShadows(
        canvas,
        box.style,
        box.style.shape(_snapped(at, box, box.rect)),
      );
    }
    final (rect, control) = (_snapped(at, box, box.frame), controlOf(box));
    if (control != null && isNative(box.style)) {
      drawOuterShadows(canvas, box.style, box.style.shape(rect));
      NativePainter(canvas, box, rect).paint(control);
      return;
    }
    if (box.legend case final legend? when paintsOf(box.style) > 0) {
      final words = (at + legend.pos) & legend.size;
      paintDecor(canvas, ink, rect, box, gap: words);
    } else if (paintsOf(box.style) > 0) {
      final collapsed = (box.grid ?? box.cell?.grid)?.collapsed ?? false;
      paintDecor(canvas, ink, rect, box, bordered: !collapsed);
    }
    if (control == Control.range) NativePainter(canvas, box, rect).thumb();
    if (box.picked) {
      canvas.drawRect(rect, Paint()..color = const Color(0x803297fd));
    }
    if (box.style.clipsText) _inkedBackground(canvas, at, box);
  }

  void content(Canvas canvas, Offset at, Box box) {
    if (box.isText) return _words.paint(canvas, at, box);
    final space = box.contentRect.shift(at);
    switch (box.tag) {
      case 'svg':
        SvgPainter(box, ink).paint(canvas, space, clipped: box.clips);
      case 'img':
        _image(canvas, _snapped(at, box, box.contentRect), at, box);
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
        if (box.bitmap?.image case final image?) {
          _picture(canvas, _snapped(at, box, box.contentRect), at, box, image);
        }
      case 'progress' || 'meter' when !isNative(box.style):
        paintPlainBar(canvas, box, space);
      case 'select':
        _choice(canvas, space, box);
        if (hasLook(box.style)) paintArrow(canvas, box, box.inner.shift(at));
      case markerTag:
        paintSymbol(canvas, at, box.style, measure.shaper);
    }
    if (box.handle != null) paintHandle(canvas, box.inner.shift(at));
    if (box.marked) _marker(canvas, at, box);
  }

  void _choice(Canvas canvas, Rect space, Box box) {
    final text = measure.shaper.shape(labelOfChoice(box), box.style);
    final look = hasLook(box.style);
    final start = space.left + (look ? 4 : 0);
    final room = look ? space.width - 16 : space.width;
    final spare = math.max(0.0, room - text.width);
    final left = switch (box.style.str('text-align')) {
      'center' => spare / 2,
      'right' || 'end' => spare,
      _ => 0.0,
    };
    final top =
        controlBaseline(box, Control.menu, measure.shaper)! - text.baseline;
    canvas
      ..save()
      ..clipRect(
        Rect.fromLTRB(
          start,
          space.top,
          start + math.max(0, room),
          space.bottom,
        ),
      )
      ..drawParagraph(
        text.paragraph,
        Offset(start + left, space.top - box.contentRect.top + top),
      )
      ..restore();
  }

  void _picture(Canvas canvas, Rect space, Offset at, Box box, ui.Image image) {
    final size = Size(image.width.toDouble(), image.height.toDouble());
    canvas
      ..save()
      ..clipRRect(innerShape(box, at))
      ..drawImageRect(
        image,
        Offset.zero & size,
        fitted(space, size, box.style.str('object-fit', 'fill'), box),
        Paint()..filterQuality = FilterQuality.medium,
      )
      ..restore();
  }

  void _image(Canvas canvas, Rect space, Offset at, Box box) {
    if (box.children.firstOrNull case final drawing?) {
      final fit = box.style.str('object-fit', 'fill');
      canvas
        ..save()
        ..clipRRect(innerShape(box, at));
      final size = concrete(measure.natural(drawing)!, space.size);
      final placed = fitted(space, size, fit, box);
      SvgPainter(drawing, ink).paint(canvas, placed);
      canvas.restore();
    } else if (ink.images('${box.props['src']}') case final image?) {
      _picture(canvas, space, at, box, image);
    }
  }

  void _inkedBackground(Canvas canvas, Offset at, Box box) {
    canvas.saveLayer(null, Paint());
    final start = box.global;
    for (final text in box.all.where((child) => child.isText)) {
      _words.stencil(canvas, at + text.global - start, text);
    }
    canvas.saveLayer(null, Paint()..blendMode = BlendMode.srcIn);
    final rect = at & box.size;
    paintBackground(canvas, rect, box.style.shape(rect), box, ink);
    canvas
      ..restore()
      ..restore();
  }

  void _marker(Canvas canvas, Offset at, Box box) {
    if (!marksOutside(box)) return;
    final shaper = measure.shaper;
    final inner = box.contentRect;
    final empty =
        inner.top +
        textBaseline(shaper.lineHeight(box.style), shaper.strut(box.style));
    final down = baselineOf(box, shaper, last: false) ?? empty;
    paintOutsideMarker(canvas, at + Offset(0, down), box, shaper);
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
