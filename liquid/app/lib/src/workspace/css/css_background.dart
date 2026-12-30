import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/painting.dart';
import 'package:vector_math/vector_math_64.dart' show Matrix4;

import 'css_border.dart';
import 'css_box.dart';
import 'css_geometry.dart';
import 'css_gradient.dart';
import 'css_ink.dart';
import 'css_inner.dart';
import 'css_limits.dart';
import 'css_style.dart';
import 'css_value.dart';

void paintBackground(
  Canvas canvas,
  Rect rect,
  RRect shape,
  Box box,
  AppInk ink, {
  double alpha = 1,
  RRect? under,
  RRect? inside,
}) {
  final style = box.style;
  final layers = style.list('background-image');
  if (style.background case final colour?) {
    final area = _area(
      box,
      rect,
      shape,
      under: under,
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
      under: inside ?? under,
      style.cycled('background-clip', index),
    );
    final still = style.cycled('background-attachment', index) == 'fixed'
        ? windowOver(box, rect.topLeft)
        : null;
    _layer(
      canvas,
      still ?? _origin(box, rect, style.cycled('background-origin', index)),
      area,
      layer,
      _placing(style, 'background', index),
      blendOf(style.cycled('background-blend-mode', index)),
      ink,
      alpha,
    );
  }
}

const _luminance = ColorFilter.matrix([
  ...[0, 0, 0, 0, 0],
  ...[0, 0, 0, 0, 0],
  ...[0, 0, 0, 0, 0],
  ...[0.2126, 0.7152, 0.0722, 0, 0],
]);

typedef DrawMask = void Function(Canvas canvas, Object id, Object? mode);

void brightened(Canvas canvas, VoidCallback draw, {required bool alpha}) {
  if (alpha) return draw();
  canvas
    ..saveLayer(null, Paint()..colorFilter = _luminance)
    ..drawColor(const Color(0xff000000), .src);
  draw();
  canvas.restore();
}

void paintMask(Canvas canvas, Rect rect, Box box, AppInk ink, DrawMask named) {
  final style = box.style;
  final layers = style.list('mask-image');
  final shape = style.shape(rect);
  for (var index = layers.length - 1; index >= 0; index--) {
    final layer = layers[index];
    final clip = style.cycled('mask-clip', index);
    final area = clip == 'no-clip'
        ? RRect.fromRectAndRadius(rect.inflate(maxTileSide.toDouble()), .zero)
        : _area(box, rect, shape, clip);
    canvas.saveLayer(
      null,
      Paint()
        ..blendMode = index == layers.length - 1
            ? .srcOver
            : _composites[style.cycled('mask-composite', index)] ?? .srcOver,
    );
    final mode = style.cycled('mask-mode', index);
    if (layer case {'id': final Object id}) {
      named(canvas, id, mode);
    } else if (layer is Json) {
      brightened(
        canvas,
        alpha: mode != 'luminance',
        () => _layer(
          canvas,
          _origin(
            box,
            rect,
            style.cycled('mask-origin', index) ?? 'border-box',
          ),
          area,
          layer,
          _placing(style, 'mask', index),
          .srcOver,
          ink,
          1,
        ),
      );
    }
    canvas.restore();
  }
}

const _composites = {
  'subtract': BlendMode.srcOut,
  'intersect': BlendMode.srcIn,
  'exclude': BlendMode.xor,
};

typedef _Placing = ({
  Object? size,
  Object? position,
  Object? repeat,
  double zoom,
  FilterQuality sampling,
});

_Placing _placing(CssStyle style, String family, int index) => (
  size: style.cycled('$family-size', index),
  position: style.cycled('$family-position', index),
  repeat: style.cycled('$family-repeat', index),
  zoom: style.zoom,
  sampling: style.sampling,
);

Rect _origin(Box box, Rect rect, Object? origin) => switch (origin) {
  'border-box' || 'stroke-box' || 'view-box' => rect,
  'content-box' || 'fill-box' => (box.border + box.padding).deflateRect(rect),
  _ => box.border.deflateRect(rect),
};

RRect _area(Box box, Rect rect, RRect shape, Object? clip, {RRect? under}) =>
    switch (clip) {
      'padding-box' => insetShape(shape, box.border),
      'content-box' ||
      'fill-box' => insetShape(shape, box.border + box.padding),
      _ => under ?? shape,
    };

typedef _Axis = ({double start, double size, double gap, bool repeats});

_Axis _axis(Object? way, double room, double start, double size) {
  if (way == 'round') {
    final count = math.max(1, (room / size).round());
    return (start: 0, size: room / count, gap: 0, repeats: true);
  }
  if (way == 'space') {
    final count = (room / size + 1e-3).floor();
    if (count < 2) return (start: start, size: size, gap: 0, repeats: false);
    final gap = (room - count * size) / (count - 1);
    return (start: 0, size: size, gap: gap, repeats: true);
  }
  return (start: start, size: size, gap: 0, repeats: way == 'repeat');
}

void _layer(
  Canvas canvas,
  Rect origin,
  RRect area,
  Json layer,
  _Placing placing,
  BlendMode blend,
  AppInk ink,
  double alpha,
) {
  final (:size, :position, :repeat, :zoom, :sampling) = placing;
  if (layer case {'icon': final String icon, 'ink': final ink}) {
    return paintIcon(
      canvas,
      icon,
      colourOf(ink) ?? const Color(0xff000000),
      area.outerRect,
    );
  }
  final image = layer['url'] is String ? ink.images('${layer['url']}') : null;
  final drawing = ink.drawings[layer['url']];
  if (layer['url'] is String && image == null && drawing == null) return;
  final natural = image == null
      ? drawing?.natural(origin.size, zoom)
      : Size(image.width.toDouble(), image.height.toDouble()) /
            number(layer['scale'], 1) *
            zoom;
  final [across, down] = repeat is List ? repeat : const ['repeat', 'repeat'];
  final wanted = _tileSize(
    origin.size,
    size,
    natural,
    roundsX: across == 'round',
    roundsY: down == 'round',
  );
  if (wanted.width < 0.5 || wanted.height < 0.5) return;
  final by = positionOf(position, origin.size, wanted);
  final x = _axis(across, origin.width, by.dx, wanted.width);
  final y = _axis(down, origin.height, by.dy, wanted.height);
  final tile = Size(x.size, y.size);
  final start = origin.topLeft + Offset(x.start, y.start);
  final paint = Paint()
    ..blendMode = blend
    ..color = .fromRGBO(0, 0, 0, alpha)
    ..filterQuality = sampling;
  final whole = start & tile;
  final covers =
      whole.left <= area.left + 0.01 &&
      whole.top <= area.top + 0.01 &&
      whole.right >= area.right - 0.01 &&
      whole.bottom >= area.bottom - 0.01;
  if (covers || !x.repeats && !y.repeats) {
    if (image != null || drawing != null) {
      canvas
        ..save()
        ..clipRRect(area);
      if (image != null) {
        canvas.drawImageRect(image, _wholeOf(image), whole, paint);
      } else {
        canvas.saveLayer(whole, paint);
        drawing!.paint(canvas, whole, zoom);
        canvas.restore();
      }
      canvas.restore();
      return;
    }
    paint
      ..color = const Color(0xff000000)
      ..shader = gradient(layer, whole, alpha);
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
  final step = Size(x.size + x.gap, y.size + y.gap);
  if (image == null && drawing == null && !ink.affordsTile(step)) {
    final (left, right) = _shown(
      x,
      area.left - start.dx,
      area.right - start.dx,
    );
    final (top, bottom) = _shown(
      y,
      area.top - start.dy,
      area.bottom - start.dy,
    );
    if ((right - left) * (bottom - top) <= _fewTiles) {
      canvas
        ..save()
        ..clipRRect(area);
      for (var row = top; row < bottom; row++) {
        for (var column = left; column < right; column++) {
          final place =
              start.translate(column * step.width, row * step.height) & tile;
          canvas.drawRect(
            place,
            Paint()
              ..isAntiAlias = false
              ..blendMode = blend
              ..shader = gradient(layer, place, alpha),
          );
        }
      }
      canvas.restore();
      return;
    }
  }
  final spaced = x.gap > 0 || y.gap > 0;
  final ui.Image pattern;
  if (image != null && !spaced) {
    pattern = image;
  } else {
    final scale = ink.tileScale(step);
    final whole = Offset.zero & (tile * scale);
    pattern = ink.tile(
      math.max(1, (step.width * scale).round()),
      math.max(1, (step.height * scale).round()),
      (drawn) {
        if (image != null) {
          drawn.drawImageRect(
            image,
            _wholeOf(image),
            whole,
            Paint()..filterQuality = sampling,
          );
        } else if (drawing != null) {
          drawing.paint(drawn, whole, zoom * scale);
        } else {
          drawn
            ..scale(scale)
            ..drawRect(
              Offset.zero & tile,
              Paint()..shader = gradient(layer, Offset.zero & tile),
            );
        }
      },
    );
  }
  final matrix = Matrix4.translationValues(start.dx, start.dy, 0)
    ..scaleByDouble(
      step.width / pattern.width,
      step.height / pattern.height,
      1,
      1,
    );
  paint.shader = ui.ImageShader(
    pattern,
    x.repeats ? .repeated : .decal,
    y.repeats ? .repeated : .decal,
    matrix.storage,
    filterQuality: sampling,
  );
  if (!identical(pattern, image)) pattern.dispose();
  canvas.drawRRect(area, paint);
}

const _fewTiles = 64;

(int, int) _shown(_Axis axis, double from, double to) {
  if (!axis.repeats) return (0, 1);
  final step = axis.size + axis.gap;
  return (((from + 0.01) / step).floor(), ((to - 0.01) / step).ceil());
}

Rect _wholeOf(ui.Image image) =>
    .fromLTWH(0, 0, image.width.toDouble(), image.height.toDouble());

Size _tileSize(
  Size space,
  Object? size,
  Size? natural, {
  bool roundsX = false,
  bool roundsY = false,
}) {
  final own = natural ?? space;
  if (size == 'cover' || size == 'contain') {
    if (natural == null) return space;
    final (x, y) = (space.width / own.width, space.height / own.height);
    return own * (size == 'cover' ? math.max(x, y) : math.min(x, y));
  }
  final (across, down) = size is List ? (size[0], size[1]) : ('auto', 'auto');
  var width = across == 'auto' ? null : resolve(across, space.width);
  var height = down == 'auto' ? null : resolve(down, space.height);
  double fitted(double room, double size) =>
      room / math.max(1, (room / size).round());
  if (natural != null && (roundsX != roundsY)) {
    if (roundsX && height == null) {
      width = fitted(space.width, width ?? own.width);
    }
    if (roundsY && width == null) {
      height = fitted(space.height, height ?? own.height);
    }
  }
  if (width != null && height != null) return Size(width, height);
  if (natural == null) {
    return Size(width ?? space.width, height ?? space.height);
  }
  if (width != null) return Size(width, width * own.height / own.width);
  if (height != null) return Size(height * own.width / own.height, height);
  return own;
}
