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

final class SvgServers {
  SvgServers(this.ink, this.draw);

  final AppInk ink;
  final DrawShape draw;
  final _open = <Box>{};

  ui.Shader? shader(Box server, Rect bounds, Rect view, double density) =>
      switch (server.tag) {
        'pattern' => _pattern(server, bounds, view, density),
        'linearGradient' || 'radialGradient' => _gradient(server, bounds, view),
        _ => null,
      };

  ui.Shader? _gradient(Box box, Rect bounds, Rect view) {
    final user = box.props['gradientUnits'] == 'userSpaceOnUse';
    if (!user && bounds.isEmpty) return null;
    double at(String name, double fallback, double basis) =>
        lengthOf(box.props[name] ?? '${fallback * 100}%', user ? basis : 1);

    final colours = <Color>[];
    final places = <double>[];
    for (final stop in box.children.where((child) => child.tag == 'stop')) {
      final colour =
          colourOf(stop.style.map['stop-color']) ?? const Color(0xff000000);
      final place = lengthOf(stop.props['offset'], 1);
      colours.add(
        colour.withValues(alpha: colour.a * stop.style.n('stop-opacity', 1)),
      );
      places.add(math.max(place.clamp(0, 1), places.lastOrNull ?? 0));
    }
    if (colours.isEmpty) return null;
    if (colours.length == 1) {
      colours.add(colours.first);
      places.add(1);
    }
    final matrix = user
        ? Matrix4.identity()
        : (Matrix4.translationValues(bounds.left, bounds.top, 0)
            ..scaleByDouble(bounds.width, bounds.height, 1, 1));
    if (box.props['gradientTransform'] case final String extra) {
      matrix.multiply(attributeMatrix(extra));
    }
    final mode = switch (box.props['spreadMethod']) {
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
      box.props['fx'] == null ? centre.dx : at('fx', 0.5, width),
      box.props['fy'] == null ? centre.dy : at('fy', 0.5, height),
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
    final tile = unitRect(box, 'patternUnits', bounds, view, Rect.zero);
    if (tile.isEmpty || !tile.isFinite) return null;
    if (!ink.spendMarks(box.all.length) || !_open.add(box)) return null;
    final scale = ink.tileScale(tile.size, density);
    final width = math.max(1, (tile.width * scale).ceil());
    final height = math.max(1, (tile.height * scale).ceil());
    final recorder = ui.PictureRecorder();
    final canvas = Canvas(recorder)
      ..scale(width / tile.width, height / tile.height);
    final inside = Offset.zero & tile.size;
    if (box.clips) canvas.clipRect(inside);
    if (viewBoxOf(box) != null) {
      canvas.transform(svgMatrix(box, inside).storage);
    } else if (box.props['patternContentUnits'] == 'objectBoundingBox') {
      canvas.scale(bounds.width, bounds.height);
    }
    for (final child in box.children) {
      draw(canvas, child);
    }
    _open.remove(box);
    final picture = recorder.endRecording();
    final image = picture.toImageSync(width, height);
    picture.dispose();
    final matrix = Matrix4.identity();
    if (box.props['patternTransform'] case final String extra) {
      matrix.multiply(attributeMatrix(extra));
    }
    matrix
      ..translateByDouble(tile.left, tile.top, 0, 1)
      ..scaleByDouble(tile.width / width, tile.height / height, 1, 1);
    return ui.ImageShader(
      image,
      TileMode.repeated,
      TileMode.repeated,
      matrix.storage,
      filterQuality: FilterQuality.low,
    );
  }
}
