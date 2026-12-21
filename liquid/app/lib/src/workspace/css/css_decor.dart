import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/painting.dart';
import 'package:vector_math/vector_math_64.dart' show Matrix4;

import 'css_box.dart';
import 'css_style.dart';
import 'css_value.dart';

typedef ImageSource = ui.Image? Function(String name);

double sigma(double blur) => blur / 2;

int paintsOf(CssStyle style) =>
    (style.background != null ? 1 : 0) +
    style.list('background-image').where((layer) => layer != null).length +
    (style.bordered ? 2 : 0) +
    style.list('box-shadow').length +
    (_outlined(style) ? 1 : 0);

bool _outlined(CssStyle style) =>
    style.str('outline-style', 'none') != 'none' &&
    style.n('outline-width', 3) > 0;

void paintDecor(
  Canvas canvas,
  Offset at,
  Box box,
  ImageSource images, {
  double alpha = 1,
}) {
  final style = box.style;
  final rect = at & box.size;
  final shape = style.shape(rect);
  if (style.list('box-shadow') case final shadows when shadows.isNotEmpty) {
    _outerShadows(canvas, style, shape, shadows);
  }
  if (!style.clipsText) {
    paintBackground(canvas, rect, shape, box, images, alpha: alpha);
  }
  if (style.list('box-shadow') case final shadows when shadows.isNotEmpty) {
    _insetShadows(canvas, box, shape, shadows);
  }
  if (style.bordered) _borders(canvas, style, shape);
  if (_outlined(style)) {
    final width = style.n('outline-width', 3);
    final grown = shape.inflate(style.n('outline-offset') + width / 2);
    final colour = colourOf(style.map['outline-color']) ?? style.colour;
    _stroked(
      canvas,
      Path()..addRRect(grown),
      colour,
      width,
      style.str('outline-style'),
    );
  }
}

void paintBackground(
  Canvas canvas,
  Rect rect,
  RRect shape,
  Box box,
  ImageSource images, {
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
      images,
      alpha,
    );
  }
}

RRect _area(Box box, Rect rect, RRect shape, Object? clip) => switch (clip) {
  'padding-box' => _inset(shape, box.border),
  'content-box' => _inset(shape, box.border + box.padding),
  _ => shape,
};

RRect _inset(RRect shape, EdgeInsets by) {
  Radius less(Radius radius, double x, double y) =>
      Radius.elliptical(math.max(0, radius.x - x), math.max(0, radius.y - y));
  return RRect.fromRectAndCorners(
    by.deflateRect(shape.outerRect),
    topLeft: less(shape.tlRadius, by.left, by.top),
    topRight: less(shape.trRadius, by.right, by.top),
    bottomRight: less(shape.brRadius, by.right, by.bottom),
    bottomLeft: less(shape.blRadius, by.left, by.bottom),
  );
}

RRect innerShape(Box box, Offset at) =>
    _inset(box.style.shape(at & box.size), box.border);

void _layer(
  Canvas canvas,
  Rect origin,
  RRect area,
  Json layer,
  Object? size,
  Object? position,
  Object? repeat,
  BlendMode blend,
  ImageSource images,
  double alpha,
) {
  final image = layer['url'] is String ? images('${layer['url']}') : null;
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
  final scale = image == null ? 2.0 : 1.0;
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

(List<Color>, List<double>) stopsOf(List<Object?> raw, double length) {
  final colours = <Color>[];
  final places = <double?>[];
  for (final entry in raw) {
    final [colour, place] = entry! as List<Object?>;
    colours.add(colourOf(colour) ?? const Color(0x00000000));
    places.add(
      place == null ? null : resolve(place, length) / math.max(length, 1e-6),
    );
  }
  places.first ??= 0;
  places.last ??= 1;
  for (var i = 1; i < places.length; i++) {
    if (places[i] != null) continue;
    final next = places.indexWhere((place) => place != null, i);
    final from = places[i - 1]!;
    places[i] = from + (places[next]! - from) / (next - i + 1);
  }
  var least = double.negativeInfinity;
  final (made, at) = (<Color>[], <double>[]);
  for (var i = 0; i < colours.length; i++) {
    least = math.max(least, places[i]!);
    final colour = colours[i];
    if (colour.a == 0) {
      if (i > 0) {
        made.add(colours[i - 1].withValues(alpha: 0));
        at.add(least);
      }
      if (i < colours.length - 1) {
        made.add(colours[i + 1].withValues(alpha: 0));
        at.add(least);
      }
    } else {
      made.add(colour);
      at.add(least);
    }
  }
  return (made, at);
}

ui.Shader gradient(Json layer, Rect rect) {
  final raw = layer['s']! as List<Object?>;
  final mode = layer['r'] == true ? TileMode.repeated : TileMode.clamp;
  final size = rect.size;
  switch (layer['g']) {
    case 'linear':
      final to = layer['to'];
      double x, y;
      if (to is List) {
        final (dx, dy) = (number(to[0]), number(to[1]));
        final across = dx != 0 && dy != 0;
        x = across ? dx * size.height : dx;
        y = across ? dy * size.width : dy;
        final norm = math.sqrt(x * x + y * y);
        (x, y) = (x / norm, y / norm);
      } else {
        final angle = number(layer['a']) * math.pi / 180;
        (x, y) = (math.sin(angle), -math.cos(angle));
      }
      final length = (size.width * x).abs() + (size.height * y).abs();
      final (colours, places) = stopsOf(raw, length);
      final start = rect.center - Offset(x, y) * (length / 2);
      final along = Offset(x, y) * length;
      final (first, last) = _span(places, mode);
      return ui.Gradient.linear(
        start + along * first,
        start + along * last,
        colours,
        _within(places, first, last),
        mode,
      );
    case 'conic':
      final centre = rect.topLeft + positionOf(layer['at'], size);
      final (colours, places) = stopsOf(raw, 100);
      final (first, last) = _span(places, mode);
      return ui.Gradient.sweep(
        centre,
        colours,
        _within(places, first, last),
        mode,
        first * 2 * math.pi,
        last * 2 * math.pi,
        (Matrix4.translationValues(centre.dx, centre.dy, 0)
              ..rotateZ((number(layer['a']) - 90) * math.pi / 180)
              ..translateByDouble(-centre.dx, -centre.dy, 0, 1))
            .storage,
      );
    default:
      final at = positionOf(layer['at'], size);
      final centre = rect.topLeft + at;
      final radii = _radii(layer, size, at);
      final (colours, places) = stopsOf(raw, radii.width);
      final (first, last) = _span(places, mode);
      final squash = radii.height / math.max(radii.width, 1e-6);
      return ui.Gradient.radial(
        centre,
        math.max(radii.width * last, 1e-3),
        colours,
        _within(places, 0, last),
        mode,
        (Matrix4.translationValues(centre.dx, centre.dy, 0)
              ..scaleByDouble(1, squash, 1, 1)
              ..translateByDouble(-centre.dx, -centre.dy, 0, 1))
            .storage,
      );
  }
}

(double, double) _span(List<double> places, TileMode mode) {
  final (first, last) = (places.first, places.last);
  if (mode == TileMode.repeated && last > first) return (first, last);
  return (math.min(0, first), math.max(1, last));
}

List<double> _within(List<double> places, double first, double last) => [
  for (final place in places) ((place - first) / (last - first)).clamp(0, 1),
];

Size _radii(Json layer, Size size, Offset at) {
  final given = layer['size'];
  final circle = layer['circle'] == true;
  if (given is List) {
    final x = resolve(given[0], size.width);
    return Size(x, circle ? x : resolve(given[1], size.height));
  }
  final (left, right) = (at.dx.abs(), (size.width - at.dx).abs());
  final (top, bottom) = (at.dy.abs(), (size.height - at.dy).abs());
  final closest = '$given'.startsWith('closest');
  final pick = closest ? math.min<double> : math.max<double>;
  final (x, y) = (pick(left, right), pick(top, bottom));
  if ('$given'.endsWith('side')) {
    final one = pick(x, y);
    return circle ? Size.square(one) : Size(x, y);
  }
  if (circle) return Size.square(math.sqrt(x * x + y * y));
  return Size(x * math.sqrt2, y * math.sqrt2);
}

void _outerShadows(
  Canvas canvas,
  CssStyle style,
  RRect shape,
  List<Object?> shadows,
) {
  final list = [
    for (final raw in shadows.reversed)
      if (raw case [num x, num y, num blur, num spread, final colour, false])
        (Offset(x.toDouble(), y.toDouble()), blur, spread, colourOf(colour)),
  ];
  if (list.isEmpty) return;
  final solid = (style.background?.a ?? 0) == 1;
  if (!solid) {
    var reach = shape.outerRect;
    for (final (offset, blur, spread, _) in list) {
      final far = shape.outerRect.shift(offset);
      reach = reach.expandToInclude(far.inflate(blur * 2.0 + spread));
    }
    canvas
      ..save()
      ..clipPath(
        Path()
          ..fillType = PathFillType.evenOdd
          ..addRect(reach.inflate(1))
          ..addRRect(shape),
      );
  }
  for (final (offset, blur, spread, colour) in list) {
    if (colour == null || colour.a == 0) continue;
    final paint = Paint()..color = colour;
    if (blur > 0) {
      paint.maskFilter = MaskFilter.blur(
        BlurStyle.normal,
        sigma(blur.toDouble()),
      );
    }
    final far = shape.shift(offset);
    canvas.drawRRect(
      spread == 0 ? far : _spread(far, spread.toDouble()),
      paint,
    );
  }
  if (!solid) canvas.restore();
}

RRect _spread(RRect shape, double by) {
  Radius grown(Radius radius) => radius == Radius.zero
      ? radius
      : Radius.elliptical(
          math.max(0, radius.x + by),
          math.max(0, radius.y + by),
        );
  return RRect.fromRectAndCorners(
    shape.outerRect.inflate(by),
    topLeft: grown(shape.tlRadius),
    topRight: grown(shape.trRadius),
    bottomRight: grown(shape.brRadius),
    bottomLeft: grown(shape.blRadius),
  );
}

void _insetShadows(Canvas canvas, Box box, RRect shape, List<Object?> shadows) {
  final inner = _inset(shape, box.border);
  for (final raw in shadows.reversed) {
    if (raw case [num x, num y, num blur, num spread, final colour, true]) {
      final hole = _spread(
        inner.shift(Offset(x.toDouble(), y.toDouble())),
        -spread.toDouble(),
      );
      final paint = Paint()..color = colourOf(colour)!;
      if (blur > 0) {
        paint.maskFilter = MaskFilter.blur(
          BlurStyle.normal,
          sigma(blur.toDouble()),
        );
      }
      canvas
        ..save()
        ..clipRRect(inner)
        ..drawPath(
          Path()
            ..fillType = PathFillType.evenOdd
            ..addRect(
              inner.outerRect.inflate(blur * 2 + 50.0 + x.abs() + y.abs()),
            )
            ..addRRect(hole),
          paint,
        )
        ..restore();
    }
  }
}

void _borders(Canvas canvas, CssStyle style, RRect shape) {
  final widths = style.borderWidths;
  final colours = style.borderColours;
  final lines = style.borderStyles;
  final insets = EdgeInsets.fromLTRB(
    widths[0],
    widths[1],
    widths[2],
    widths[3],
  );
  final inner = _inset(shape, insets);
  final even =
      widths.toSet().length == 1 &&
      colours.toSet().length == 1 &&
      lines.toSet().length == 1;
  if (even) {
    if (lines.first == 'solid') {
      if (colours.first.a > 0) {
        canvas.drawDRRect(shape, inner, Paint()..color = colours.first);
      }
    } else {
      final middle = _inset(shape, insets / 2);
      _stroked(
        canvas,
        Path()..addRRect(middle),
        colours.first,
        widths.first,
        lines.first,
      );
    }
    return;
  }
  final (outer, hole) = (shape.outerRect, inner.outerRect);
  final corners = [
    outer.topLeft,
    outer.topRight,
    outer.bottomRight,
    outer.bottomLeft,
  ];
  final within = [
    hole.topLeft,
    hole.topRight,
    hole.bottomRight,
    hole.bottomLeft,
  ];
  const edges = [(3, 0), (0, 1), (1, 2), (2, 3)];
  for (var side = 0; side < 4; side++) {
    if (widths[side] <= 0 || colours[side].a == 0) continue;
    final (from, to) = edges[side];
    canvas
      ..save()
      ..clipPath(
        Path()..addPolygon([
          corners[from],
          corners[to],
          within[to],
          within[from],
        ], true),
        doAntiAlias: style.rounded,
      );
    if (lines[side] == 'solid') {
      canvas.drawDRRect(shape, inner, Paint()..color = colours[side]);
    } else {
      final middle = _inset(shape, insets / 2);
      _stroked(
        canvas,
        Path()..addRRect(middle),
        colours[side],
        widths[side],
        lines[side],
      );
    }
    canvas.restore();
  }
}

void paintLines(
  Canvas canvas,
  Offset at,
  Box box,
  TextPainter painter, {
  required bool over,
}) {
  var from = 0;
  for (final piece in box.pieces!) {
    final start = from;
    from += piece.text.length;
    var lined = piece.box ?? box.parent!;
    bool plain(Box box) =>
        box.style.str('text-decoration-line', 'none') == 'none';
    while (plain(lined) && !identical(lined, box.parent)) {
      lined = lined.parent!;
    }
    final style = lined.style;
    final lines = style.str('text-decoration-line', 'none').split(' ');
    if (piece.atomic || lines.contains('line-through') != over) continue;
    if (!over && lines.first == 'none') continue;
    final size = style.fontSize;
    final width = style.map['text-decoration-thickness'] is num
        ? style.n('text-decoration-thickness')
        : math.max(1.0, size / 16);
    final gap = style.map['text-underline-offset'] is num
        ? style.n('text-underline-offset')
        : size * 0.1;
    final colour = colourOf(style.map['text-decoration-color']) ?? style.colour;
    final places = painter.getBoxesForSelection(
      TextSelection(baseOffset: start, extentOffset: from),
    );
    for (final place in places) {
      final base = place.bottom - (place.bottom - place.top - size) / 2;
      final heights = [
        if (lines.contains('underline')) base - size * 0.16 + gap + width / 2,
        if (lines.contains('overline')) base - size,
        if (over) base - size * 0.44,
      ];
      for (final height in heights) {
        final line = style.str('text-decoration-style');
        final path = Path()..moveTo(place.left, height);
        if (line == 'wavy') {
          final step = width * 2;
          var up = true;
          for (var x = place.left; x < place.right; x += step) {
            path.relativeQuadraticBezierTo(
              step / 2,
              up ? -step : step,
              step,
              0,
            );
            up = !up;
          }
        } else {
          path.lineTo(place.right, height);
        }
        if (line == 'double') {
          final paint = Paint()
            ..color = colour
            ..style = PaintingStyle.stroke
            ..strokeWidth = width;
          canvas
            ..drawPath(path.shift(at), paint)
            ..drawPath(path.shift(at + Offset(0, width * 2)), paint);
        } else {
          _stroked(canvas, path.shift(at), colour, width, line);
        }
      }
    }
  }
}

void _stroked(
  Canvas canvas,
  Path path,
  Color colour,
  double width,
  String line,
) {
  final paint = Paint()
    ..color = colour
    ..style = PaintingStyle.stroke
    ..strokeWidth = width;
  switch (line) {
    case 'dashed':
      canvas.drawPath(dashed(path, [width * 3, width * 2]), paint);
    case 'dotted':
      paint.strokeCap = StrokeCap.round;
      canvas.drawPath(dashed(path, [0.01, width * 2]), paint);
    case 'double':
      final third = width / 3;
      canvas.drawPath(path, paint);
      canvas.drawPath(
        path,
        Paint()
          ..blendMode = BlendMode.clear
          ..style = PaintingStyle.stroke
          ..strokeWidth = third,
      );
    default:
      canvas.drawPath(path, paint);
  }
}

Path dashed(Path path, List<double> pattern, [double offset = 0]) {
  final total = pattern.fold(0.0, (sum, dash) => sum + dash);
  if (total <= 0) return path;
  final made = Path();
  var count = 0;
  for (final metric in path.computeMetrics()) {
    var index = 0;
    var at = -(offset % total);
    while (at < metric.length && count < 10000) {
      final length = pattern[index % pattern.length];
      if (index.isEven && at + length > 0) {
        made.addPath(
          metric.extractPath(math.max(0, at), at + math.max(length, 0.01)),
          Offset.zero,
        );
        count++;
      }
      at += length;
      index++;
    }
  }
  return made;
}

ColorFilter? colourFilter(String name, double amount) {
  List<double> mix(double r, double g, double b) => [
    r + (1 - r) * amount,
    g - g * amount,
    b - b * amount,
    0,
    0,
    r - r * amount,
    g + (1 - g) * amount,
    b - b * amount,
    0,
    0,
    r - r * amount,
    g - g * amount,
    b + (1 - b) * amount,
    0,
    0,
    0,
    0,
    0,
    1,
    0,
  ];
  List<double> scaled(double by, double add) => [
    by,
    0,
    0,
    0,
    add,
    0,
    by,
    0,
    0,
    add,
    0,
    0,
    by,
    0,
    add,
    0,
    0,
    0,
    1,
    0,
  ];
  switch (name) {
    case 'brightness':
      return ColorFilter.matrix(scaled(amount, 0));
    case 'contrast':
      return ColorFilter.matrix(scaled(amount, 127.5 * (1 - amount)));
    case 'invert':
      return ColorFilter.matrix(scaled(1 - 2 * amount, 255 * amount));
    case 'opacity':
      return ColorFilter.matrix([
        1,
        0,
        0,
        0,
        0,
        0,
        1,
        0,
        0,
        0,
        0,
        0,
        1,
        0,
        0,
        0,
        0,
        0,
        amount,
        0,
      ]);
    case 'saturate':
      return ColorFilter.matrix(mix(0.213, 0.715, 0.072));
    case 'grayscale':
      amount = 1 - math.min(1, amount);
      return ColorFilter.matrix(mix(0.2126, 0.7152, 0.0722));
    case 'sepia':
      final rest = 1 - math.min(1, amount);
      return ColorFilter.matrix([
        0.393 + 0.607 * rest,
        0.769 - 0.769 * rest,
        0.189 - 0.189 * rest,
        0,
        0,
        0.349 - 0.349 * rest,
        0.686 + 0.314 * rest,
        0.168 - 0.168 * rest,
        0,
        0,
        0.272 - 0.272 * rest,
        0.534 - 0.534 * rest,
        0.131 + 0.869 * rest,
        0,
        0,
        0,
        0,
        0,
        1,
        0,
      ]);
    case 'hue-rotate':
      final turn = amount * math.pi / 180;
      final (c, s) = (math.cos(turn), math.sin(turn));
      return ColorFilter.matrix([
        0.213 + c * 0.787 - s * 0.213,
        0.715 - c * 0.715 - s * 0.715,
        0.072 - c * 0.072 + s * 0.928,
        0,
        0,
        0.213 - c * 0.213 + s * 0.143,
        0.715 + c * 0.285 + s * 0.140,
        0.072 - c * 0.072 - s * 0.283,
        0,
        0,
        0.213 - c * 0.213 - s * 0.787,
        0.715 - c * 0.715 + s * 0.715,
        0.072 + c * 0.928 + s * 0.072,
        0,
        0,
        0,
        0,
        0,
        1,
        0,
      ]);
  }
  return null;
}

ui.ImageFilter? imageFilter(List<Object?> filters) {
  ui.ImageFilter? made;
  for (final raw in filters) {
    final part = raw! as List<Object?>;
    final name = '${part[0]}';
    if (name == 'drop-shadow') continue;
    final amount = number(part[1]);
    if (name == 'blur' && amount <= 0) continue;
    final ui.ImageFilter? next = name == 'blur'
        ? ui.ImageFilter.blur(
            sigmaX: amount,
            sigmaY: amount,
            tileMode: TileMode.decal,
          )
        : colourFilter(name, amount);
    if (next == null) continue;
    made = made == null
        ? next
        : ui.ImageFilter.compose(outer: next, inner: made);
  }
  return made;
}

Path? clipPath(List<Object?> clip, Rect rect) {
  final size = rect.size;
  switch (clip) {
    case ['ellipse', final x, final y, final cx, final cy, final circle]:
      final at = Offset(resolve(cx, size.width), resolve(cy, size.height));
      double radius(Object? value, double near, double far, double basis) =>
          switch (value) {
            'closest-side' => math.min(near, far),
            'farthest-side' => math.max(near, far),
            _ => resolve(value, basis),
          };
      final diagonal =
          math.sqrt(size.width * size.width + size.height * size.height) /
          math.sqrt2;
      final round = circle == true;
      final across = radius(
        x,
        at.dx,
        size.width - at.dx,
        round ? diagonal : size.width,
      );
      final down = radius(
        y,
        at.dy,
        size.height - at.dy,
        round ? diagonal : size.height,
      );
      final least = round && x is String ? math.min(across, down) : across;
      return Path()..addOval(
        Rect.fromCenter(
          center: rect.topLeft + at,
          width: least * 2,
          height: (round ? least : down) * 2,
        ),
      );
    case ['inset', final top, final right, final bottom, final left, final r]:
      return Path()..addRRect(
        RRect.fromRectAndRadius(
          Rect.fromLTRB(
            rect.left + resolve(left, size.width),
            rect.top + resolve(top, size.height),
            rect.right - resolve(right, size.width),
            rect.bottom - resolve(bottom, size.height),
          ),
          Radius.circular(resolve(r, size.width)),
        ),
      );
    case ['polygon', final List<Object?> points]:
      return Path()..addPolygon([
        for (final point in points) rect.topLeft + positionOf(point, size),
      ], true);
    case ['path', final d]:
      return svgPath('$d').shift(rect.topLeft);
    default:
      return null;
  }
}

final _pathToken = RegExp(
  r'[a-zA-Z]|[-+]?(?:\d+\.?\d*|\.\d+)(?:[eE][-+]?\d+)?',
);

Path svgPath(String d) {
  final tokens = [for (final found in _pathToken.allMatches(d)) found[0]!];
  final path = Path();
  var index = 0;
  var (x, y, startX, startY) = (0.0, 0.0, 0.0, 0.0);
  var (controlX, controlY) = (0.0, 0.0);
  var command = '';
  var last = '';
  bool more() =>
      index < tokens.length && !RegExp('^[a-zA-Z]').hasMatch(tokens[index]);
  double next() => more() ? double.parse(tokens[index++]) : 0;
  double flag() {
    if (!more()) return 0;
    final token = tokens[index];
    if (token.length > 1 && (token[0] == '0' || token[0] == '1')) {
      tokens[index] = token.substring(1);
      return double.parse(token[0]);
    }
    return next();
  }

  while (index < tokens.length) {
    if (!more()) {
      command = tokens[index++];
    } else if (command == 'M') {
      command = 'L';
    } else if (command == 'm') {
      command = 'l';
    }
    final by = command == command.toLowerCase();
    final (ox, oy) = by ? (x, y) : (0.0, 0.0);
    final kind = command.toUpperCase();
    switch (kind) {
      case 'M':
        (x, y) = (ox + next(), oy + next());
        (startX, startY) = (x, y);
        path.moveTo(x, y);
      case 'L':
        (x, y) = (ox + next(), oy + next());
        path.lineTo(x, y);
      case 'H':
        x = ox + next();
        path.lineTo(x, y);
      case 'V':
        y = oy + next();
        path.lineTo(x, y);
      case 'C' || 'S':
        final smooth = kind == 'S';
        final reflect = smooth && 'CS'.contains(last) && last.isNotEmpty;
        final x1 = smooth ? (reflect ? 2 * x - controlX : x) : ox + next();
        final y1 = smooth ? (reflect ? 2 * y - controlY : y) : oy + next();
        (controlX, controlY) = (ox + next(), oy + next());
        (x, y) = (ox + next(), oy + next());
        path.cubicTo(x1, y1, controlX, controlY, x, y);
      case 'Q' || 'T':
        final smooth = kind == 'T';
        final reflect = 'QT'.contains(last) && last.isNotEmpty;
        if (smooth) {
          (controlX, controlY) = reflect
              ? (2 * x - controlX, 2 * y - controlY)
              : (x, y);
        } else {
          (controlX, controlY) = (ox + next(), oy + next());
        }
        (x, y) = (ox + next(), oy + next());
        path.quadraticBezierTo(controlX, controlY, x, y);
      case 'A':
        final (rx, ry, turn) = (next(), next(), next());
        final (large, sweep) = (flag() != 0, flag() != 0);
        (x, y) = (ox + next(), oy + next());
        path.arcToPoint(
          Offset(x, y),
          radius: Radius.elliptical(rx.abs(), ry.abs()),
          rotation: turn,
          largeArc: large,
          clockwise: sweep,
        );
      case 'Z':
        path.close();
        (x, y) = (startX, startY);
      default:
        index++;
    }
    last = kind;
  }
  return path;
}
