import 'dart:math' as math;

import 'package:flutter/painting.dart';

import 'css_gradient.dart';
import 'css_ink.dart';
import 'css_limits.dart';
import 'css_style.dart';
import 'css_value.dart';

Json? borderImage(CssStyle style) {
  final source = style.list('border-image-source');
  return source.isEmpty ? null : source.first as Json?;
}

typedef _Tiles = ({double start, double size, double step, int count});

_Tiles _tiles(Object? way, double room, double size) {
  switch (way) {
    case 'repeat':
      final count = 2 * ((room / size - 1) / 2).ceil() + 1;
      return (
        start: (room - count * size) / 2,
        size: size,
        step: size,
        count: math.max(1, count),
      );
    case 'round':
      final count = math.max(1, (room / size).round());
      return (start: 0, size: room / count, step: room / count, count: count);
    case 'space':
      final count = (room / size + 1e-3).floor();
      final gap = (room - count * size) / (count + 1);
      return (start: gap, size: size, step: size + gap, count: count);
    default:
      return (start: 0, size: room, step: room, count: 1);
  }
}

bool paintBorderImage(Canvas canvas, AppInk ink, CssStyle style, Rect rect) {
  final layer = borderImage(style);
  if (layer == null) return false;
  final edges = style.borderWidths;
  final outset = style.list('border-image-outset');
  final widths = style.list('border-image-width');
  final cuts = style.list('border-image-slice');
  final ways = style.list('border-image-repeat');
  const order = [3, 0, 1, 2];
  double side(List<Object?> given, int at, double basis, double auto) {
    final value = given.isEmpty ? null : given[order[at]];
    return switch (value) {
      null => edges[at],
      'auto' => auto,
      [final num times] => times * edges[at],
      _ => math.max(0, resolve(value, basis)),
    };
  }

  final out = [
    for (var at = 0; at < 4; at++)
      outset.isEmpty ? 0.0 : side(outset, at, 0, 0),
  ];
  final area = EdgeInsets.fromLTRB(
    out[0],
    out[1],
    out[2],
    out[3],
  ).inflateRect(rect);
  if (area.isEmpty) return true;
  final image = layer['url'] is String ? ink.images('${layer['url']}') : null;
  final drawing = ink.drawings[layer['url']];
  if (layer['url'] is String && image == null && drawing == null) return false;
  final size = image != null
      ? Size(image.width.toDouble(), image.height.toDouble()) /
            number(layer['scale'], 1) *
            style.zoom
      : drawing?.natural(area.size, style.zoom) ?? area.size;
  final cut = [
    for (var at = 0; at < 4; at++)
      () {
        final long = at.isEven ? size.width : size.height;
        return resolve(
          cuts.isEmpty ? const [0, 100] : cuts[order[at]],
          long,
        ).clamp(0.0, long);
      }(),
  ];
  var wide = [
    for (var at = 0; at < 4; at++)
      side(widths, at, at.isEven ? area.width : area.height, cut[at]),
  ];
  final fit = math.min(
    1.0,
    math.min(
      area.width / math.max(1e-9, wide[0] + wide[2]),
      area.height / math.max(1e-9, wide[1] + wide[3]),
    ),
  );
  wide = [for (final width in wide) (width * fit).roundToDouble()];
  final from = [0.0, cut[0], size.width - cut[2], size.width];
  final down = [0.0, cut[1], size.height - cut[3], size.height];
  final x = [area.left, area.left + wide[0], area.right - wide[2], area.right];
  final y = [area.top, area.top + wide[1], area.bottom - wide[3], area.bottom];
  final [across, along] = ways.isEmpty ? const ['stretch', 'stretch'] : ways;
  double scaled(int one, int other) => cut[one] > 0 && wide[one] > 0
      ? wide[one] / cut[one]
      : cut[other] > 0 && wide[other] > 0
      ? wide[other] / cut[other]
      : 1;
  final whole = Offset.zero & size;
  void draw(Rect source, Rect target) {
    if (image != null) {
      final by = image.width / size.width;
      canvas.drawImageRect(
        image,
        Rect.fromLTRB(
          source.left * by,
          source.top * by,
          source.right * by,
          source.bottom * by,
        ),
        target,
        Paint()..filterQuality = FilterQuality.medium,
      );
      return;
    }
    canvas
      ..save()
      ..clipRect(target)
      ..translate(target.left, target.top)
      ..scale(target.width / source.width, target.height / source.height)
      ..translate(-source.left, -source.top);
    if (drawing != null) {
      drawing.paint(canvas, whole, style.zoom);
    } else {
      canvas.drawRect(source, Paint()..shader = gradient(layer, whole));
    }
    canvas.restore();
  }

  for (var row = 0; row < 3; row++) {
    for (var column = 0; column < 3; column++) {
      final middle = row == 1 && column == 1;
      if (middle && (cuts.isEmpty || cuts[4] != true)) continue;
      final source = Rect.fromLTRB(
        from[column],
        down[row],
        from[column + 1],
        down[row + 1],
      );
      final target = Rect.fromLTRB(
        x[column],
        y[row],
        x[column + 1],
        y[row + 1],
      );
      if (source.width <= 0 ||
          source.height <= 0 ||
          target.width <= 0 ||
          target.height <= 0) {
        continue;
      }
      final flat = switch (row) {
        0 => scaled(1, 1),
        2 => scaled(3, 3),
        _ => scaled(1, 3),
      };
      final tall = switch (column) {
        0 => scaled(0, 0),
        2 => scaled(2, 2),
        _ => scaled(0, 2),
      };
      final tile = Size(source.width * flat, source.height * tall);
      final dense =
          (target.width / tile.width + 2) * (target.height / tile.height + 2) >
          maxBorderTiles;
      final h = _tiles(
        column == 1 && !dense ? across : null,
        target.width,
        tile.width,
      );
      final v = _tiles(
        row == 1 && !dense ? along : null,
        target.height,
        tile.height,
      );
      final cropped =
          h.count * v.count > 1 ||
          h.size > target.width ||
          v.size > target.height;
      if (cropped) {
        canvas
          ..save()
          ..clipRect(target);
      }
      for (var i = 0; i < h.count; i++) {
        for (var j = 0; j < v.count; j++) {
          draw(
            source,
            Rect.fromLTWH(
              target.left + h.start + i * h.step,
              target.top + v.start + j * v.step,
              h.size,
              v.size,
            ),
          );
        }
      }
      if (cropped) canvas.restore();
    }
  }
  return true;
}
