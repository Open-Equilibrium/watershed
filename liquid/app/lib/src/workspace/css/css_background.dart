import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/painting.dart';
import 'package:vector_math/vector_math_64.dart' show Matrix4;

import 'css_border.dart';
import 'css_box.dart';
import 'css_gradient.dart';
import 'css_ink.dart';
import 'css_inner.dart';
import 'css_style.dart';
import 'css_value.dart';

void paintBackground(
  Canvas canvas,
  Rect rect,
  RRect shape,
  Box box,
  AppInk ink, {
  double alpha = 1,
}) {
  final style = box.style;
  final layers = style.list('background-image');
  if (style.background case final colour?) {
    final area = _area(
      box,
      rect,
      shape,
      layers.isEmpty
          ? style.cycled('background-clip', 0)
          : style.cycled('background-clip', layers.length - 1),
    );
    canvas.drawRRect(
      area,
      Paint()
        ..isAntiAlias = style.rounded || box.style.transformed
        ..color = colour.withValues(alpha: colour.a * alpha),
    );
  }
  for (var index = layers.length - 1; index >= 0; index--) {
    final layer = layers[index];
    if (layer is! Json) continue;
    final area = _area(
      box,
      rect,
      shape,
      style.cycled('background-clip', index),
    );
    _layer(
      canvas,
      box.border.deflateRect(rect),
      area,
      layer,
      style.cycled('background-size', index),
      style.cycled('background-position', index),
      style.cycled('background-repeat', index),
      blendOf(style.cycled('background-blend-mode', index)),
      ink,
      alpha,
    );
  }
}

RRect _area(Box box, Rect rect, RRect shape, Object? clip) => switch (clip) {
  'padding-box' => insetShape(shape, box.border),
  'content-box' => insetShape(shape, box.border + box.padding),
  _ => shape,
};

void _layer(
  Canvas canvas,
  Rect origin,
  RRect area,
  Json layer,
  Object? size,
  Object? position,
  Object? repeat,
  BlendMode blend,
  AppInk ink,
  double alpha,
) {
  if (layer case {'icon': final String icon, 'ink': final ink}) {
    return paintIcon(
      canvas,
      icon,
      colourOf(ink) ?? const Color(0xff000000),
      area.outerRect,
    );
  }
  final image = layer['url'] is String ? ink.images('${layer['url']}') : null;
  if (layer['url'] is String && image == null) return;
  final natural = image == null
      ? null
      : Size(image.width.toDouble(), image.height.toDouble());
  final tile = _tileSize(origin.size, size, natural);
  if (tile.width < 0.5 || tile.height < 0.5) return;
  final start = origin.topLeft + positionOf(position, origin.size, tile);
  final [across, down] = repeat is List ? repeat : const ['repeat', 'repeat'];
  final paint = Paint()
    ..blendMode = blend
    ..color = Color.fromRGBO(0, 0, 0, alpha)
    ..filterQuality = FilterQuality.medium;
  final whole = start & tile;
  final covers =
      whole.left <= area.left + 0.01 &&
      whole.top <= area.top + 0.01 &&
      whole.right >= area.right - 0.01 &&
      whole.bottom >= area.bottom - 0.01;
  if (covers || across == 'no-repeat' && down == 'no-repeat') {
    if (image != null) {
      canvas
        ..save()
        ..clipRRect(area);
      canvas.drawImageRect(image, Offset.zero & natural!, whole, paint);
      canvas.restore();
      return;
    }
    paint.shader = gradient(layer, whole);
    if (covers) {
      canvas.drawRRect(area, paint);
    } else {
      canvas
        ..save()
        ..clipRRect(area)
        ..drawRect(whole, paint)
        ..restore();
    }
    return;
  }
  final scale = image == null ? ink.tileScale(tile) : 1.0;
  final ui.Image pattern;
  if (image != null) {
    pattern = image;
  } else {
    final recorder = ui.PictureRecorder();
    final size = Offset.zero & (tile * scale);
    Canvas(
      recorder,
    ).drawRect(size, Paint()..shader = gradient(_scaled(layer, scale), size));
    final picture = recorder.endRecording();
    pattern = picture.toImageSync(
      math.max(1, (tile.width * scale).round()),
      math.max(1, (tile.height * scale).round()),
    );
    picture.dispose();
  }
  final matrix = Matrix4.translationValues(start.dx, start.dy, 0)
    ..scaleByDouble(
      tile.width / pattern.width,
      tile.height / pattern.height,
      1,
      1,
    );
  paint.shader = ui.ImageShader(
    pattern,
    across == 'repeat' ? TileMode.repeated : TileMode.decal,
    down == 'repeat' ? TileMode.repeated : TileMode.decal,
    matrix.storage,
    filterQuality: FilterQuality.medium,
  );
  canvas.drawRRect(area, paint);
}

Json _scaled(Json layer, double scale) => {
  ...layer,
  's': [
    for (final raw in layer['s']! as List)
      if (raw case [final colour, num px])
        [colour, px * scale]
      else if (raw case [final colour, [num px, num share]])
        [
          colour,
          [px * scale, share],
        ]
      else
        raw,
  ],
};

Size _tileSize(Size space, Object? size, Size? natural) {
  final own = natural ?? space;
  if (size == 'cover' || size == 'contain') {
    if (natural == null) return space;
    final (x, y) = (space.width / own.width, space.height / own.height);
    return own * (size == 'cover' ? math.max(x, y) : math.min(x, y));
  }
  if (size is! List) return own;
  final (across, down) = (size[0], size[1]);
  final width = across == 'auto' ? null : resolve(across, space.width);
  final height = down == 'auto' ? null : resolve(down, space.height);
  if (width != null && height != null) return Size(width, height);
  if (natural == null) {
    return Size(width ?? space.width, height ?? space.height);
  }
  if (width != null) return Size(width, width * own.height / own.width);
  if (height != null) return Size(height * own.width / own.height, height);
  return own;
}
