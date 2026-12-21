import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/painting.dart';
import 'package:vector_math/vector_math_64.dart' show Matrix4;

import 'css_box.dart';
import 'css_filter.dart';
import 'css_ink.dart';
import 'css_replaced.dart';
import 'css_shape.dart';
import 'css_svg_marker.dart';
import 'css_svg_shape.dart';
import 'css_svg_text.dart';
import 'css_transform.dart';
import 'css_value.dart';

final class SvgPainter {
  SvgPainter(this.svg, this.shaper) : view = viewOf(svg) {
    for (final box in svg.all) {
      if (box.props['id'] case final String id) {
        if (box.tag.endsWith('Gradient')) _gradients[id] = box;
        if (box.tag == 'marker') _markers[id] = box;
      }
    }
  }

  final Box svg;
  final TextShaper shaper;
  final Rect view;
  Matrix4? _root;

  AppInk get ink => shaper.ink;

  final _gradients = <String, Box>{};
  final _markers = <String, Box>{};
  final _drawing = <Box>{};

  void paint(Canvas canvas, Rect rect, {bool clipped = true}) {
    canvas.save();
    if (clipped) canvas.clipRect(rect);
    _root = Matrix4.fromFloat64List(canvas.getTransform());
    canvas.transform(svgMatrix(svg, rect).storage);
    for (final child in svg.children) {
      _shape(canvas, child);
    }
    canvas.restore();
  }

  void _shape(Canvas canvas, Box box) {
    final style = box.style;
    if (undrawnShapes.contains(box.tag) || style.display == 'none') return;
    final matrix = shapeMatrix(box, view);
    final filters = changes(style.filters);
    final grouped =
        style.opacity < 1 &&
            (box.children.isNotEmpty ||
                strokes(box) && fills(box) ||
                marked(box)) ||
        filters ||
        style.blend != null;
    if (matrix != null) {
      canvas
        ..save()
        ..transform(matrix.storage);
    }
    void draw() {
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
            _path(canvas, box, pathOf(box, view.size), alpha);
        }
      }
      if (box.tag != 'text') {
        for (final child in box.children) {
          _shape(canvas, child);
        }
      }
    }

    if (grouped) {
      final space = ink.upright(canvas.getTransform());
      final paint = Paint()
        ..color = Color.fromRGBO(0, 0, 0, style.opacity)
        ..blendMode = style.blend ?? BlendMode.srcOver;
      if (filters) paint.imageFilter = imageFilter(style.filters, space);
      space.layer(canvas, paint, draw);
    } else {
      draw();
    }
    if (matrix != null) canvas.restore();
  }

  void _marks(Canvas canvas, Box shape) {
    for (final (id, joint, side) in markersOn(shape)) {
      final marker = _markers[id];
      if (marker == null || !ink.spendMarks(marker.all.length)) continue;
      final place = markerPlace(marker, shape, joint, side, view.size);
      if (place == null || !_drawing.add(marker)) continue;
      final (matrix, tile) = place;
      canvas
        ..save()
        ..transform(matrix.storage);
      if (marker.clips) canvas.clipRect(tile);
      canvas.transform(svgMatrix(marker, tile).storage);
      for (final child in marker.children) {
        _shape(canvas, child);
      }
      canvas.restore();
      _drawing.remove(marker);
    }
  }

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
    if (!user && (bounds.width <= 0 || bounds.height <= 0)) return null;
    double at(String name, double fallback, double basis) {
      final raw = box.props[name];
      if (raw == null) return fallback * (user ? basis : 1);
      return lengthOf(raw, user ? basis : 1);
    }

    final tile = switch (box.props['spreadMethod']) {
      'reflect' => TileMode.mirror,
      'repeat' => TileMode.repeated,
      _ => TileMode.clamp,
    };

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
        : (Matrix4.translationValues(bounds.left, bounds.top, 0)
            ..scaleByDouble(bounds.width, bounds.height, 1, 1));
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
        tile,
        matrix.storage,
      );
    }
    final (cx, cy) = (at('cx', 0.5, width), at('cy', 0.5, height));
    return ui.Gradient.radial(
      Offset(cx, cy),
      math.max(at('r', 0.5, diagonal(view.size)), 1e-3),
      colours,
      places,
      tile,
      matrix.storage,
      Offset(
        box.props['fx'] == null ? cx : at('fx', 0.5, width),
        box.props['fy'] == null ? cy : at('fy', 0.5, height),
      ),
    );
  }

  Paint? _filled(Box box, Rect bounds, double alpha) => _paint(
    box.style.map['fill'],
    bounds,
    alpha * box.style.n('fill-opacity', 1),
    const Color(0xff000000),
  );

  Paint? _stroked(Box box, Rect bounds, double alpha) {
    final style = box.style;
    final width = strokeOf(box, view.size);
    if (width <= 0) return null;
    final stroke = _paint(
      style.map['stroke'],
      bounds,
      alpha * style.n('stroke-opacity', 1),
      null,
    );
    return stroke
      ?..style = PaintingStyle.stroke
      ..strokeWidth = width
      ..strokeMiterLimit = style.n('stroke-miterlimit', 4)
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
  }

  void _path(Canvas canvas, Box box, Path path, double alpha) {
    final bounds = path.getBounds();
    final crisp = const {
      'crispedges',
      'optimizespeed',
    }.contains(box.style.str('shape-rendering'));
    for (final name in paintOrder(box.style)) {
      switch (name) {
        case 'fill' when box.tag != 'line':
          final fill = _filled(box, bounds, alpha);
          if (fill != null) canvas.drawPath(path, fill..isAntiAlias = !crisp);
        case 'stroke':
          final stroke = _stroked(box, bounds, alpha);
          if (stroke == null) continue;
          _stroke(canvas, box, path, stroke..isAntiAlias = !crisp);
        case 'markers':
          if (marked(box)) _marks(canvas, box);
      }
    }
  }

  void _stroke(Canvas canvas, Box box, Path path, Paint stroke) {
    final style = box.style;
    if (style.str('vector-effect') == 'non-scaling-stroke') {
      final root = _root;
      final back = root == null ? null : Matrix4.tryInvert(root);
      if (back != null) {
        final here = Matrix4.fromFloat64List(canvas.getTransform());
        final local = back.multiplied(here);
        final undo = Matrix4.tryInvert(local);
        if (undo == null) return;
        stroke.strokeWidth *= svg.style.zoom;
        canvas
          ..save()
          ..transform(undo.storage);
        _line(
          canvas,
          box,
          path.transform(local.storage),
          stroke,
          svg.style.zoom,
        );
        canvas.restore();
        return;
      }
    }
    _line(canvas, box, path, stroke, 1);
  }

  void _line(Canvas canvas, Box box, Path path, Paint stroke, double zoom) {
    final style = box.style;
    final basis = diagonal(view.size);
    var pattern = [
      for (final dash in style.list('stroke-dasharray')) resolve(dash, basis),
    ];
    var line = path;
    if (pattern.isNotEmpty) {
      if (pattern.length.isOdd) pattern = [...pattern, ...pattern];
      var scale = zoom;
      if (box.props['pathLength'] case final given? when number(given) > 0) {
        final length = path.computeMetrics().fold(
          0.0,
          (sum, m) => sum + m.length,
        );
        scale = length / number(given);
      }
      line = ink.dashed(path, [
        for (final dash in pattern) dash * scale,
      ], resolve(style.map['stroke-dashoffset'], basis) * scale);
    }
    canvas.drawPath(line, stroke);
  }

  void _text(Canvas canvas, Box box, double alpha) {
    final text = SvgText(shaper, box, view.size);
    box.shapeCache = text.bounds;
    text.paint(canvas, (name, bounds) {
      return switch (name) {
        'fill' => _filled(box, bounds, alpha),
        'stroke' => _stroked(box, bounds, alpha),
        _ => null,
      };
    });
  }
}

final class SvgDrawing implements Drawing {
  SvgDrawing(this._svg, this._ink);

  final Box _svg;
  final AppInk _ink;
  late final _painter = SvgPainter(_svg, TextShaper(_ink));
  late final _own = naturalOf(_svg, _ink.images)!;

  @override
  Size? natural(Size room, double zoom) {
    if (_own.ratio == null && (_own.width == null || _own.height == null)) {
      return null;
    }
    return concrete(_own, room / zoom) * zoom;
  }

  @override
  void paint(Canvas canvas, Rect rect, double zoom) {
    final (:width, :height, ratio: _) = _own;
    final size = width != null && height != null
        ? Size(width, height)
        : rect.size / zoom;
    if (size.isEmpty) return;
    canvas
      ..save()
      ..translate(rect.left, rect.top)
      ..scale(rect.width / size.width, rect.height / size.height);
    _painter.paint(canvas, Offset.zero & size);
    canvas.restore();
  }
}
