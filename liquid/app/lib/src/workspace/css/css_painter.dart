import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';

import 'css_border.dart';
import 'css_box.dart';
import 'css_kinds.dart';
import 'css_clip.dart';
import 'css_columns.dart';
import 'css_content.dart';
import 'css_control.dart';
import 'css_decor.dart';
import 'css_filter.dart';
import 'css_geometry.dart';
import 'css_glass.dart';
import 'css_gradient.dart';
import 'css_ink.dart';
import 'css_record.dart';
import 'css_space.dart';
import 'css_style.dart';
import 'css_value.dart';

final class ScenePainter {
  ScenePainter(this.content);

  final ContentPainter content;

  Slice? _inColumn;

  bool _shown(Box box) => _inColumn?.starts(box) ?? true;

  AppInk get ink => content.ink;

  void paint(PaintingContext context, Offset offset, Box root) {
    ink.renew();
    final grouped = root.layers.any((layer) => layer.style.blend != null);
    _group(context, offset, root, grouped);
  }

  void _group(PaintingContext context, Offset at, Box box, bool grouped) {
    if (!grouped || box.heavy) return _content(context, at, box);
    context.canvas.saveLayer(null, Paint());
    _content(context, at, box);
    context.canvas.restore();
  }

  void _context(PaintingContext context, Offset at, Box box) {
    final style = box.style;
    if (style.opacity <= 0 && !box.heavy) return;
    if (style.deepens) return _space(context, at, box);
    if (turnedAway(box)) return;
    final matrix = boxMatrix(box);
    if (matrix == null) return _effects(context, at, box);
    if (matrix.determinant().abs() < 1e-9) return;
    context.pushTransform(
      box.heavy,
      at,
      matrix,
      (context, at) => _effects(context, at, box),
    );
  }

  void _space(PaintingContext context, Offset at, Box root) {
    for (final plane in planesOf(root)) {
      final box = plane.box;
      void paint(PaintingContext context, Offset at) => box.style.deepens
          ? _content(context, at, box)
          : _effects(context, at, box);
      context.pushTransform(box.heavy, at, plane.matrix, (context, at) {
        if (plane.shape(at) case final shape?) {
          context.pushClipPath(
            box.heavy,
            Offset.zero,
            shape.getBounds(),
            shape,
            (context, _) => paint(context, at),
            clipBehavior: Clip.hardEdge,
          );
        } else {
          paint(context, at);
        }
      });
    }
  }

  void _effects(PaintingContext context, Offset at, Box box) {
    final style = box.style;
    void clipped(PaintingContext context, Offset at) {
      final path = clipPath(style, at & box.size);
      if (path == null) return _filtered(context, at, box);
      context.pushClipPath(
        box.heavy,
        Offset.zero,
        path.getBounds(),
        path,
        (context, _) => _filtered(context, at, box),
      );
    }

    void masked(PaintingContext context, Offset at) {
      if (style.mask is! Map || box.heavy) return clipped(context, at);
      context.canvas.saveLayer(null, Paint());
      clipped(context, at);
      context.canvas
        ..drawRect(
          (at & box.size).inflate(0.5),
          Paint()
            ..blendMode = BlendMode.dstIn
            ..shader = gradient(style.mask! as Json, at & box.size),
        )
        ..restore();
    }

    if (_veil(style) >= 1 && style.blend == null) return masked(context, at);
    if (box.heavy) {
      context.pushOpacity(at, (style.opacity * 255).round(), masked);
      return;
    }
    if (style.blend == null &&
        box.children.isEmpty &&
        box.drawing == null &&
        box.bitmap == null &&
        box.tag != 'img' &&
        paintsOf(style) == 1 &&
        controlOf(box) == null &&
        !outlined(style) &&
        style.list('box-shadow').isEmpty &&
        style.filters.isEmpty &&
        style.mask is! Map &&
        style.clip.isEmpty) {
      paintDecor(context.canvas, ink, at & box.size, box, alpha: style.opacity);
      return;
    }
    context.canvas.saveLayer(
      null,
      Paint()
        ..color = Color.fromRGBO(0, 0, 0, _veil(style))
        ..blendMode = style.blend ?? BlendMode.srcOver,
    );
    masked(context, at);
    context.canvas.restore();
  }

  bool _folded(CssStyle style) =>
      style.opacity < 1 &&
      style.mask is! Map &&
      imageFilter(style.filters) != null &&
      !style.filters.any((filter) => (filter! as List).first == 'drop-shadow');

  double _veil(CssStyle style) => _folded(style) ? 1 : style.opacity;

  void _filtered(PaintingContext context, Offset at, Box box) {
    final style = box.style;
    final filters = style.filters;
    if (filters.isEmpty) return _backed(context, at, box);
    final filter = imageFilter([
      ...filters,
      if (_folded(style)) ['opacity', style.opacity],
    ]);
    if (box.heavy) {
      if (filter == null) return _backed(context, at, box);
      context.pushLayer(
        ImageFilterLayer(imageFilter: filter),
        (context, at) => _backed(context, at, box),
        at,
      );
      return;
    }
    final canvas = context.canvas;
    for (final raw in filters) {
      if (raw case ['drop-shadow', num x, num y, num blur, final colour]) {
        canvas
          ..save()
          ..translate(x.toDouble(), y.toDouble())
          ..saveLayer(
            null,
            Paint()
              ..imageFilter = ui.ImageFilter.blur(
                sigmaX: soft(blur),
                sigmaY: soft(blur),
                tileMode: TileMode.decal,
              )
              ..colorFilter = ColorFilter.mode(
                colourOf(colour) ?? const Color(0x00000000),
                BlendMode.srcIn,
              ),
          );
        _content(context, at, box);
        canvas
          ..restore()
          ..restore();
      }
    }
    if (filter == null) return _content(context, at, box);
    canvas.saveLayer(null, Paint()..imageFilter = filter);
    _content(context, at, box);
    canvas.restore();
  }

  void _backed(PaintingContext context, Offset at, Box box) {
    final filters = box.style.backdrop;
    if (imageFilter(filters) == null) {
      final grouped = box.layers.any((layer) => layer.style.blend != null);
      return _group(context, at, box, grouped);
    }
    final shape = box.style.shape(at & box.size);
    context.pushClipRRect(true, Offset.zero, shape.outerRect, shape, (
      context,
      _,
    ) {
      context.pushLayer(
        GlassLayer(filters, at & box.size),
        (_, _) {},
        Offset.zero,
      );
    });
    _content(context, at, box);
  }

  Record _record(Box box) {
    final slice = _inColumn;
    if (!identical(slice?.strip, box)) {
      return box.record ??= recordOf(box, content);
    }
    final records = box.columns!.records;
    if (box.record == null) {
      box.record = (self: const [], flow: const []);
      records.clear();
    }
    return records[slice!.column] ??= recordOf(box, content, slice);
  }

  void _content(PaintingContext context, Offset at, Box box) {
    final record = _record(box);
    final layers = box.style.deepens
        ? box.layers.where((layer) => !identical(layer.parent, box))
        : box.layers;
    final below = layers.takeWhile((layer) => (layer.z ?? 0) < 0);
    _draw(context, at, record.self);
    for (final layer in below) {
      _layer(context, at, box, layer);
    }
    _draw(context, at, record.flow);
    for (final layer in layers.skipWhile((layer) => (layer.z ?? 0) < 0)) {
      _layer(context, at, box, layer);
    }
    if (box.clips) content.bars(context.canvas, at, box);
  }

  void _draw(PaintingContext context, Offset at, List<Entry> entries) {
    for (final entry in entries) {
      switch (entry) {
        case Drawn(:final picture):
          context.canvas
            ..save()
            ..translate(at.dx, at.dy)
            ..drawPicture(picture)
            ..restore();
        case Live(:final box, at: final place, :final clips):
          _clipped(
            context,
            at,
            clips,
            box.heavy,
            (context) => _live(context, at + place, entry),
          );
      }
    }
  }

  void _clipped(
    PaintingContext context,
    Offset at,
    List<BoxClip> clips,
    bool heavy,
    void Function(PaintingContext context) paint,
  ) {
    if (clips.isEmpty) return paint(context);
    final (box, place) = clips.first;
    final shape = clipShape(box, at + place);
    context.pushClipRRect(
      heavy,
      Offset.zero,
      shape.outerRect,
      shape,
      (context, _) => _clipped(context, at, clips.sublist(1), heavy, paint),
    );
  }

  void _layer(PaintingContext context, Offset at, Box owner, Box layer) {
    final clips = <BoxClip>[];
    final start = owner.global;
    for (var up = layer.anchor; up != null; up = up.anchor) {
      if (up.clips && up.within(owner)) {
        clips.insert(0, (up, up.global - start));
      }
      if (identical(up, owner)) break;
    }
    if (_inColumn case final slice? when identical(slice.strip, owner)) {
      switch (slice.of(layer)) {
        case Part.none:
          return;
        case Part.some:
          clips.insert(0, slice.band);
        case Part.all:
      }
    }
    final place = layer.global - start + stuck(layer);
    _clipped(
      context,
      at,
      clips,
      layer.heavy,
      (context) => layer.columns != null
          ? _columns(context, at + place, layer, layer.columns!)
          : layer.stacks
          ? _context(context, at + place, layer)
          : _content(context, at + place, layer),
    );
  }

  void _columns(
    PaintingContext context,
    Offset at,
    Box strip,
    ColumnStrip columns,
  ) {
    paintRules(context.canvas, ink, at, strip);
    final outside = _inColumn;
    for (var column = 0; column < columns.used; column++) {
      _inColumn = Slice(strip, column);
      _content(context, at + columns.offset(column), strip);
    }
    _inColumn = outside;
  }

  void _live(PaintingContext context, Offset at, Live entry) {
    final box = entry.box;
    if (entry.back) content.back(context.canvas, at, box);
    if (!entry.front) return;
    if (box.kit == null || box.tag == 'select') {
      content.content(context.canvas, at, box);
    }
    if (box.child case final child? when box.isWidget && _shown(box)) {
      context.paintChild(child, at + box.fieldRect.topLeft);
    }
  }
}
