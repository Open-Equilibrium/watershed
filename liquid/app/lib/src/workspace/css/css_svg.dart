import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/painting.dart';
import 'package:vector_math/vector_math_64.dart' show Matrix4;

import 'css_box.dart';
import 'css_decor.dart';
import 'css_style.dart';
import 'css_value.dart';

Rect? viewBoxOf(Box svg) {
  final raw = '${svg.props['viewBox'] ?? ''}'.trim();
  final parts = [
    for (final part in raw.split(RegExp(r'[\s,]+'))) double.tryParse(part),
  ];
  if (parts.length != 4 || parts.contains(null)) return null;
  return Rect.fromLTWH(parts[0]!, parts[1]!, parts[2]!, parts[3]!);
}

Matrix4 svgMatrix(Box svg, Rect rect) {
  final view = viewBoxOf(svg);
  final matrix = Matrix4.translationValues(rect.left, rect.top, 0);
  if (view == null || view.isEmpty) return matrix;
  var (x, y) = (rect.width / view.width, rect.height / view.height);
  final fit = '${svg.props['preserveAspectRatio'] ?? 'xMidYMid meet'}';
  if (fit != 'none') {
    x = y = fit.contains('slice') ? math.max(x, y) : math.min(x, y);
  }
  final spare = Offset(
    rect.width - view.width * x,
    rect.height - view.height * y,
  );
  double share(String least, String most) =>
      fit == 'none' || fit.contains(least)
      ? 0
      : fit.contains(most)
      ? 1
      : 0.5;
  return matrix
    ..translateByDouble(
      spare.dx * share('xMin', 'xMax'),
      spare.dy * share('YMin', 'YMax'),
      0,
      1,
    )
    ..scaleByDouble(x, y, 1, 1)
    ..translateByDouble(-view.left, -view.top, 0, 1);
}

final class SvgPainter {
  SvgPainter(this.svg, this.fonts)
    : view = viewBoxOf(svg) ?? Offset.zero & svg.size {
    for (final box in svg.all) {
      if (box.tag.endsWith('Gradient') && box.props['id'] is String) {
        _gradients['${box.props['id']}'] = box;
      }
    }
  }

  final Box svg;
  final CssFonts fonts;
  final Rect view;
  final _gradients = <String, Box>{};

  void paint(Canvas canvas, Rect rect) {
    canvas
      ..save()
      ..clipRect(rect)
      ..transform(svgMatrix(svg, rect).storage);
    for (final child in svg.children) {
      _shape(canvas, child);
    }
    canvas.restore();
  }

  static const _hidden = {'defs', 'linearGradient', 'radialGradient', 'stop'};

  Matrix4? _matrix(Box box) {
    final attribute = box.props['transform'];
    if (attribute == null && !box.style.transformed) return null;
    final matrix = Matrix4.identity();
    if (box.style.transformed) {
      final origin = box.style.map['transform-origin'];
      final at = origin == null
          ? Offset.zero
          : positionOf(origin, view.size) + view.topLeft;
      matrix
        ..translateByDouble(at.dx, at.dy, 0, 1)
        ..multiply(matrixOf(box.style.list('translate'), view.size))
        ..multiply(matrixOf(box.style.list('rotate'), view.size))
        ..multiply(matrixOf(box.style.list('scale'), view.size))
        ..multiply(matrixOf(box.style.list('transform'), view.size))
        ..translateByDouble(-at.dx, -at.dy, 0, 1);
    } else {
      matrix.multiply(attributeMatrix('$attribute'));
    }
    return matrix;
  }

  void _shape(Canvas canvas, Box box) {
    final style = box.style;
    if (_hidden.contains(box.tag) || style.display == 'none') return;
    final matrix = _matrix(box);
    final filter = imageFilter(style.filters);
    final grouped =
        style.opacity < 1 &&
            (box.children.isNotEmpty || _strokes(style) && _fills(style)) ||
        filter != null ||
        style.blend != null;
    if (matrix != null) {
      canvas
        ..save()
        ..transform(matrix.storage);
    }
    if (grouped) {
      final paint = Paint()
        ..color = Color.fromRGBO(0, 0, 0, style.opacity)
        ..blendMode = style.blend ?? BlendMode.srcOver;
      if (filter != null) paint.imageFilter = filter;
      canvas.saveLayer(null, paint);
    }
    final alpha = grouped ? 1.0 : style.opacity;
    if (style.visible) {
      switch (box.tag) {
        case 'g' || 'svg':
          break;
        case 'text':
          _text(canvas, box, alpha);
        case '#text':
          break;
        default:
          _path(canvas, box, pathOf(box), alpha);
      }
    }
    if (box.tag != 'text') {
      for (final child in box.children) {
        _shape(canvas, child);
      }
    }
    if (grouped) canvas.restore();
    if (matrix != null) canvas.restore();
  }

  bool _strokes(CssStyle style) =>
      style.map['stroke'] != null && style.map['stroke'] != 'none';

  bool _fills(CssStyle style) => style.map['fill'] != 'none';

  Paint? _paint(Object? source, Rect bounds, double alpha, Color? fallback) {
    if (source == 'none') return null;
    if (source case {'id': final id}) {
      final shader = _gradient(_gradients['$id'], bounds, alpha);
      return shader == null ? null : (Paint()..shader = shader);
    }
    final colour = colourOf(source) ?? fallback;
    if (colour == null) return null;
    return Paint()..color = colour.withValues(alpha: colour.a * alpha);
  }

  ui.Shader? _gradient(Box? box, Rect bounds, double alpha) {
    if (box == null) return null;
    final user = box.props['gradientUnits'] == 'userSpaceOnUse';
    double at(String name, double fallback, double basis) {
      final raw = box.props[name];
      if (raw == null) return fallback * (user ? basis : 1);
      if ('$raw'.endsWith('%')) {
        final share = number('$raw'.replaceAll('%', '')) / 100;
        return user ? share * basis : share;
      }
      return number(raw);
    }

    final colours = <Color>[];
    final places = <double>[];
    for (final stop in box.children.where((child) => child.tag == 'stop')) {
      final colour =
          colourOf(stop.style.map['stop-color']) ?? const Color(0xff000000);
      final raw = '${stop.props['offset'] ?? 0}';
      final place = raw.endsWith('%')
          ? number(raw.replaceAll('%', '')) / 100
          : number(raw);
      colours.add(
        colour.withValues(
          alpha: colour.a * stop.style.n('stop-opacity', 1) * alpha,
        ),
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
        : (Matrix4.translationValues(bounds.left, bounds.top, 0)..scaleByDouble(
            math.max(bounds.width, 1e-3),
            math.max(bounds.height, 1e-3),
            1,
            1,
          ));
    if (box.props['gradientTransform'] case final String extra) {
      matrix.multiply(attributeMatrix(extra));
    }
    final (width, height) = (view.width, view.height);
    if (box.tag == 'linearGradient') {
      return ui.Gradient.linear(
        Offset(at('x1', 0, width), at('y1', 0, height)),
        Offset(at('x2', 1, width), at('y2', 0, height)),
        colours,
        places,
        TileMode.clamp,
        matrix.storage,
      );
    }
    return ui.Gradient.radial(
      Offset(at('cx', 0.5, width), at('cy', 0.5, height)),
      math.max(at('r', 0.5, width), 1e-3),
      colours,
      places,
      TileMode.clamp,
      matrix.storage,
    );
  }

  void _path(Canvas canvas, Box box, Path path, double alpha) {
    final style = box.style;
    final bounds = path.getBounds();
    final fill = box.tag == 'line'
        ? null
        : _paint(
            style.map['fill'],
            bounds,
            alpha * style.n('fill-opacity', 1),
            const Color(0xff000000),
          );
    if (fill != null) canvas.drawPath(path, fill);
    final stroke = _paint(
      style.map['stroke'],
      bounds,
      alpha * style.n('stroke-opacity', 1),
      null,
    );
    final width = style.n('stroke-width', 1);
    if (stroke == null || width <= 0) return;
    stroke
      ..style = PaintingStyle.stroke
      ..strokeWidth = width
      ..strokeCap = switch (style.str('stroke-linecap')) {
        'round' => StrokeCap.round,
        'square' => StrokeCap.square,
        _ => StrokeCap.butt,
      }
      ..strokeJoin = switch (style.str('stroke-linejoin')) {
        'round' => StrokeJoin.round,
        'bevel' => StrokeJoin.bevel,
        _ => StrokeJoin.miter,
      };
    var pattern = [
      for (final dash in style.list('stroke-dasharray')) number(dash),
    ];
    var line = path;
    if (pattern.isNotEmpty) {
      if (pattern.length.isOdd) pattern = [...pattern, ...pattern];
      var scale = 1.0;
      if (box.props['pathLength'] case final given? when number(given) > 0) {
        final length = path.computeMetrics().fold(
          0.0,
          (sum, m) => sum + m.length,
        );
        scale = length / number(given);
      }
      line = dashed(path, [
        for (final dash in pattern) dash * scale,
      ], style.n('stroke-dashoffset') * scale);
    }
    canvas.drawPath(line, stroke);
  }

  void _text(Canvas canvas, Box box, double alpha) {
    final style = box.style;
    final words = [
      for (final child in box.children)
        if (child.tag == '#text') '${child.props['text']}',
    ].join().replaceAll(RegExp(r'\s+'), ' ').trim();
    if (words.isEmpty) return;
    final colour = colourOf(style.map['fill']) ?? const Color(0xff000000);
    if (style.map['fill'] == 'none') return;
    final ink = colour.withValues(
      alpha: colour.a * alpha * style.n('fill-opacity', 1),
    );
    final painter = TextPainter(
      text: TextSpan(
        text: words,
        style: style.text(fonts, ink: ink),
      ),
      textDirection: TextDirection.ltr,
    )..layout();
    final anchor = style.str('text-anchor', 'start');
    final back = anchor == 'middle'
        ? painter.width / 2
        : anchor == 'end'
        ? painter.width
        : 0.0;
    final ascent = painter.computeDistanceToActualBaseline(
      TextBaseline.alphabetic,
    );
    final up = switch ('${box.props['dominantBaseline'] ?? ''}') {
      'middle' || 'central' => painter.height / 2,
      'hanging' || 'text-before-edge' => 0.0,
      _ => ascent,
    };
    painter.paint(
      canvas,
      Offset(
        number(box.props['x']) + number(box.props['dx']) - back,
        number(box.props['y']) + number(box.props['dy']) - up,
      ),
    );
    painter.dispose();
  }

  Box? hit(Offset at, Rect rect) {
    final inverse = Matrix4.tryInvert(svgMatrix(svg, rect));
    if (inverse == null) return null;
    return _hit(svg.children, MatrixUtils.transformPoint(inverse, at));
  }

  Box? _hit(List<Box> shapes, Offset at) {
    for (final box in shapes.reversed) {
      if (_hidden.contains(box.tag) || !box.style.touchable) continue;
      var local = at;
      if (_matrix(box) case final matrix?) {
        final inverse = Matrix4.tryInvert(matrix);
        if (inverse == null) continue;
        local = MatrixUtils.transformPoint(inverse, at);
      }
      if (box.children.isNotEmpty) {
        if (_hit(box.children, local) case final found?) return found;
      }
      if (const {'g', '#text', 'text'}.contains(box.tag)) continue;
      final path = pathOf(box);
      if (_fills(box.style) && path.contains(local)) return box;
      final reach = math.max(3, box.style.n('stroke-width', 1) / 2 + 1);
      if (_strokes(box.style) &&
          path.getBounds().inflate(reach.toDouble()).contains(local)) {
        for (final metric in path.computeMetrics()) {
          for (var d = 0.0; d <= metric.length; d += reach) {
            final point = metric.getTangentForOffset(d)?.position;
            if (point != null && (point - local).distance <= reach) return box;
          }
        }
      }
    }
    return null;
  }
}

Path pathOf(Box box) => (box.shapeCache ??= _pathOf(box)) as Path;

Path _pathOf(Box box) {
  double at(String name) => number(box.props[name]);
  switch (box.tag) {
    case 'path':
      final path = svgPath('${box.props['d'] ?? ''}');
      if (box.style.str('fill-rule') == 'evenodd') {
        path.fillType = PathFillType.evenOdd;
      }
      return path;
    case 'rect':
      final rx = number(box.props['rx'], at('ry'));
      return Path()..addRRect(
        RRect.fromRectAndRadius(
          Rect.fromLTWH(at('x'), at('y'), at('width'), at('height')),
          Radius.elliptical(rx, number(box.props['ry'], rx)),
        ),
      );
    case 'circle':
      return Path()..addOval(
        Rect.fromCircle(center: Offset(at('cx'), at('cy')), radius: at('r')),
      );
    case 'ellipse':
      return Path()..addOval(
        Rect.fromCenter(
          center: Offset(at('cx'), at('cy')),
          width: at('rx') * 2,
          height: at('ry') * 2,
        ),
      );
    case 'line':
      return Path()
        ..moveTo(at('x1'), at('y1'))
        ..lineTo(at('x2'), at('y2'));
    case 'polyline' || 'polygon':
      final parts = [
        for (final part in '${box.props['points'] ?? ''}'.trim().split(
          RegExp(r'[\s,]+'),
        ))
          double.tryParse(part) ?? 0,
      ];
      return Path()..addPolygon([
        for (var i = 0; i + 1 < parts.length; i += 2)
          Offset(parts[i], parts[i + 1]),
      ], box.tag == 'polygon');
    default:
      return Path();
  }
}

Matrix4 attributeMatrix(String text) {
  final matrix = Matrix4.identity();
  for (final found in RegExp(r'(\w+)\s*\(([^)]*)\)').allMatches(text)) {
    final args = [
      for (final part in found[2]!.trim().split(RegExp(r'[\s,]+')))
        double.tryParse(part.replaceAll(RegExp('px|deg'), '')) ?? 0,
    ];
    double at(int index, [double fallback = 0]) =>
        index < args.length ? args[index] : fallback;
    switch (found[1]) {
      case 'translate':
        matrix.translateByDouble(at(0), at(1), 0, 1);
      case 'scale':
        matrix.scaleByDouble(at(0, 1), at(1, at(0, 1)), 1, 1);
      case 'rotate':
        matrix
          ..translateByDouble(at(1), at(2), 0, 1)
          ..rotateZ(at(0) * math.pi / 180)
          ..translateByDouble(-at(1), -at(2), 0, 1);
      case 'skewX':
        matrix.multiply(
          Matrix4.identity()..setEntry(0, 1, math.tan(at(0) * math.pi / 180)),
        );
      case 'skewY':
        matrix.multiply(
          Matrix4.identity()..setEntry(1, 0, math.tan(at(0) * math.pi / 180)),
        );
      case 'matrix':
        matrix.multiply(
          Matrix4.fromList([
            at(0),
            at(1),
            0,
            0,
            at(2),
            at(3),
            0,
            0,
            0,
            0,
            1,
            0,
            at(4),
            at(5),
            0,
            1,
          ]),
        );
    }
  }
  return matrix;
}
