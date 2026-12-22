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
import 'css_space.dart';
import 'css_svg.dart';
import 'css_table_border.dart';
import 'css_text.dart';
import 'css_value.dart';

final class ContentPainter {
  ContentPainter(this.measure);

  final BoxMeasure measure;

  late final _words = TextInk(measure.shaper);

  AppInk get ink => measure.ink;

  void outline(Canvas canvas, Offset at, Box box, Box owner) => box.isText
      ? _words.outlines(canvas, at, box, owner)
      : paintOutline(canvas, ink, _snapped(at, box, box.rect), box);

  Rect _snapped(Offset at, Box box, Rect rect) =>
      snapped(rect.shift(at), seatOf(box) - at);

  RRect _filled(Offset at, Box box) => insetShape(
    box.style.shape(_snapped(at, box, box.rect)),
    box.border + box.padding,
  );

  void _behind(Canvas canvas, Offset at, Box box) {
    final area = _snapped(at, box, box.rect);
    paintBehind(box.cell!, (part, rect) {
      final whole = _snapped(at, box, rect);
      canvas
        ..save()
        ..clipRect(area);
      paintBackground(canvas, whole, part.style.shape(whole), part, ink);
      if (part.tabled?['row'] == true) {
        drawInsetShadows(canvas, part, part.style.shape(whole));
      }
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
      final apart = collapsed && box.cell != null && box.layered;
      if (apart) {
        canvas
          ..save()
          ..clipRect(box.border.deflateRect(rect));
      }
      paintDecor(canvas, ink, rect, box, bordered: !collapsed);
      if (apart) canvas.restore();
    }
    if (box.picked) {
      canvas.drawRect(rect, Paint()..color = const Color(0x803297fd));
    }
    if (box.style.clipsText) _inkedBackground(canvas, at, box);
  }

  void words(Canvas canvas, Offset at, Box box, Box owner) =>
      _words.paint(canvas, at, box, owner);

  void content(Canvas canvas, Offset at, Box box) {
    final space = box.contentRect.shift(at);
    switch (box.tag) {
      case 'svg':
        final whole = _snapped(at, box, box.rect);
        final by = whole.topLeft - box.rect.topLeft - at;
        SvgPainter(box, measure.shaper, away: seatOf(box) - at).paint(
          canvas,
          space.shift(by),
          clipped: box.clips,
          shape: box.clips ? _filled(at, box) : null,
        );
      case 'img':
        _image(canvas, _snapped(at, box, box.contentRect), at, box);
      case 'canvas':
        if (box.drawing case (final picture, final isolated)) {
          canvas
            ..save()
            ..clipRRect(_filled(at, box))
            ..translate(space.left, space.top)
            ..scale(box.style.zoom);
          if (isolated) canvas.saveLayer(null, Paint());
          canvas.drawPicture(picture);
          if (isolated) canvas.restore();
          canvas.restore();
        }
        if (box.bitmap?.image case final image?) {
          _picture(canvas, _snapped(at, box, box.contentRect), at, box, image);
        }
      case 'select':
        _choice(canvas, space, box);
        if (hasLook(box.style)) paintArrow(canvas, box, box.inner.shift(at));
      case markerTag:
        paintSymbol(canvas, at, box.style, measure.shaper);
    }
    if (box.handle != null) paintHandle(canvas, box, box.inner.shift(at));
    if (box.marked) _marker(canvas, at, box);
  }

  void _choice(Canvas canvas, Rect space, Box box) {
    final text = measure.shaper.shape(
      labelOfChoice(box),
      box.style,
      rtl: box.style.rtl,
    );
    final look = hasLook(box.style);
    final zoom = box.style.zoom;
    final start = space.left + (look ? (box.style.rtl ? 12 : 4) * zoom : 0);
    final room = look ? space.width - 16 * zoom : space.width;
    final spare = math.max(0.0, room - text.width);
    final left = spare * box.style.leaning;
    final base = controlBaseline(box, Control.menu, measure.shaper)!;
    canvas
      ..save()
      ..clipRect(
        Rect.fromLTRB(
          start,
          space.top,
          start + math.max(0, room),
          space.bottom,
        ),
      );
    text.paint(
      canvas,
      Offset(
        start + left,
        space.top - box.contentRect.top + base + level(seatOf(box).dy + base),
      ),
    );
    canvas.restore();
  }

  void _picture(Canvas canvas, Rect space, Offset at, Box box, ui.Image image) {
    final size = Size(image.width.toDouble(), image.height.toDouble());
    canvas
      ..save()
      ..clipRRect(_filled(at, box))
      ..drawImageRect(
        image,
        Offset.zero & size,
        fitted(
          space,
          size * box.style.zoom,
          box.style.str('object-fit', 'fill'),
          box,
        ),
        Paint()..filterQuality = FilterQuality.medium,
      )
      ..restore();
  }

  void _image(Canvas canvas, Rect space, Offset at, Box box) {
    if (box.children.firstOrNull case final drawing?) {
      final fit = box.style.str('object-fit', 'fill');
      canvas
        ..save()
        ..clipRRect(_filled(at, box));
      final size = concrete(measure.natural(drawing)!, space.size);
      final placed = fitted(space, size, fit, box);
      SvgPainter(
        drawing,
        measure.shaper,
        away: seatOf(box) - at,
      ).paint(canvas, placed);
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
    final y = down + level(seatOf(box).dy + down);
    final x = box.style.rtl ? box.size.width : 0.0;
    paintOutsideMarker(canvas, at + Offset(x, y), box, shaper);
  }

  void bars(Canvas canvas, Offset at, Box box) {
    final style = box.style;
    final width = style.str('scrollbar-width');
    if (width == 'none' || box.bar <= 0) return;
    final range = box.scrollRange;
    final inner = box.inner.shift(at);
    final own = colourOf(style.list('scrollbar-color').firstOrNull);
    final colour = own ?? style.colour.withValues(alpha: 0.5);
    final paint = Paint()..color = colour.withValues(alpha: colour.a * box.bar);
    final zoom = style.zoom;
    void bar(Rect thumb) => canvas.drawRRect(
      RRect.fromRectAndRadius(thumb, Radius.circular(3 * zoom)),
      paint,
    );
    if (style.scrollsY && range.height > 0.5) {
      final share = inner.height / (inner.height + range.height);
      final length = math.max(20.0 * zoom, inner.height * share - 4 * zoom);
      final room = inner.height - 4 * zoom - length;
      final top = inner.top + 2 * zoom + room * box.scroll.dy / range.height;
      final side = style.rtl ? inner.left + 2 * zoom : inner.right - 7 * zoom;
      bar(Rect.fromLTWH(side, top, 5 * zoom, length));
    }
    if (style.scrollsX && range.width > 0.5) {
      final share = inner.width / (inner.width + range.width);
      final length = math.max(20.0 * zoom, inner.width * share - 4 * zoom);
      final room = inner.width - 4 * zoom - length;
      final along = (box.scroll.dx - box.leftmost) / range.width;
      final left = inner.left + 2 * zoom + room * along;
      bar(Rect.fromLTWH(left, inner.bottom - 7 * zoom, length, 5 * zoom));
    }
  }
}
