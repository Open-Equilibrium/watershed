import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/painting.dart';
import 'package:vector_math/vector_math_64.dart' show Matrix4;

import 'css_box.dart';
import 'css_ink.dart';
import 'css_svg_shape.dart';
import 'css_transform.dart';
import 'css_value.dart';

typedef DrawShape = void Function(Canvas canvas, Box shape);

final class SvgServers(final AppInk ink, final DrawShape draw) {
  final _open = <Box>{};

  void rest() => _open.clear();

  ui.Shader? shader(Box server, Rect bounds, Rect view, double density) =>
      switch (server.tag) {
        'pattern' => _pattern(server, bounds, view, density),
        'linearGradient' || 'radialGradient' => _gradient(server, bounds, view),
        _ => null,
      };

  ui.Shader? _gradient(Box box, Rect bounds, Rect view) {
    final chain = <Box>{};
    Box? from = box;
    while (from != null &&
        from.tag.endsWith('Gradient') &&
        (chain.isEmpty || ink.spendMarks(1)) &&
        chain.add(from)) {
      from = shapeNamed(
        from,
        '${from.props['href'] ?? ''}'.replaceFirst('#', ''),
        null,
      );
    }
    Object? prop(String name) =>
        chain.map((box) => box.props[name]).nonNulls.firstOrNull;
    final stops = chain
        .map((box) => box.children.where((child) => child.tag == 'stop'))
        .where((stops) => stops.isNotEmpty)
        .firstOrNull;
    if (stops == null) return null;
    final user = prop('gradientUnits') == 'userSpaceOnUse';
    if (!user && bounds.isEmpty) return null;
    double at(String name, double fallback, double basis) =>
        lengthOf(prop(name) ?? '${fallback * 100}%', user ? basis : 1);

    final colours = <Color>[];
    final places = <double>[];
    for (final stop in stops) {
      final colour =
          colourOf(stop.style.map['stop-color']) ?? const Color(0xff000000);
      final place = lengthOf(stop.props['offset'], 1);
      colours.add(
        colour.withValues(alpha: colour.a * stop.style.n('stop-opacity', 1)),
      );
      places.add(math.max(place.clamp(0, 1), places.lastOrNull ?? 0));
    }
    if (colours.length == 1) {
      colours.add(colours.first);
      places.add(1);
    }
    final matrix = user
        ? Matrix4.identity()
        : (Matrix4.translationValues(bounds.left, bounds.top, 0)
            ..scaleByDouble(bounds.width, bounds.height, 1, 1));
    if (prop('gradientTransform') case final String extra) {
      matrix.multiply(attributeMatrix(extra));
    }
    final mode = switch (prop('spreadMethod')) {
      'reflect' => TileMode.mirror,
      'repeat' => TileMode.repeated,
      _ => TileMode.clamp,
    };
    final (width, height) = (view.width, view.height);
    if (box.tag == 'linearGradient') {
      return ui.Gradient.linear(
        Offset(at('x1', 0, width), at('y1', 0, height)),
        Offset(at('x2', 1, width), at('y2', 0, height)),
        colours,
        places,
        mode,
        matrix.storage,
      );
    }
    final centre = Offset(at('cx', 0.5, width), at('cy', 0.5, height));
    final focus = Offset(
      prop('fx') == null ? centre.dx : at('fx', 0.5, width),
      prop('fy') == null ? centre.dy : at('fy', 0.5, height),
    );
    return ui.Gradient.radial(
      centre,
      math.max(at('r', 0.5, diagonal(view.size)), 1e-3),
      colours,
      places,
      mode,
      matrix.storage,
      focus == centre ? null : focus,
    );
  }

  ui.Shader? _pattern(Box box, Rect bounds, Rect view, double density) {
    final tile = unitRect(box, 'patternUnits', bounds, view, .zero);
    if (tile.isEmpty || !tile.isFinite) return null;
    if (!ink.spendMarks(box.all.length) || _open.contains(box)) return null;
    final scale = ink.tileScale(tile.size, density);
    final width = math.max(1, (tile.width * scale).ceil());
    final height = math.max(1, (tile.height * scale).ceil());
    final inside = Offset.zero & tile.size;
    _open.add(box);
    final image = ink.tile(width, height, (canvas) {
      canvas.scale(width / tile.width, height / tile.height);
      if (box.clips) canvas.clipRect(inside);
      if (viewBoxOf(box) != null) {
        canvas.transform(svgMatrix(box, inside).storage);
      } else if (box.props['patternContentUnits'] == 'objectBoundingBox') {
        canvas.scale(bounds.width, bounds.height);
      }
      for (final child in box.children) {
        draw(canvas, child);
      }
    });
    _open.remove(box);
    final matrix = Matrix4.identity();
    if (box.props['patternTransform'] case final String extra) {
      matrix.multiply(attributeMatrix(extra));
    }
    matrix
      ..translateByDouble(tile.left, tile.top, 0, 1)
      ..scaleByDouble(tile.width / width, tile.height / height, 1, 1);
    final shader = ui.ImageShader(
      image,
      .repeated,
      .repeated,
      matrix.storage,
      filterQuality: .low,
    );
    image.dispose();
    return shader;
  }
}
