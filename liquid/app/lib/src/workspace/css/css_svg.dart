import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/painting.dart';
import 'package:vector_math/vector_math_64.dart' show Matrix4;

import 'css_box.dart';
import 'css_filter.dart';
import 'css_ink.dart';
import 'css_replaced.dart';
import 'css_svg_marker.dart';
import 'css_svg_shape.dart';
import 'css_transform.dart';
import 'css_value.dart';

final class SvgPainter {
  SvgPainter(this.svg, this.ink) : view = viewOf(svg) {
    for (final box in svg.all) {
      if (box.props['id'] case final String id) {
        if (box.tag.endsWith('Gradient')) _gradients[id] = box;
        if (box.tag == 'marker') _markers[id] = box;
      }
    }
  }

  final Box svg;
  final AppInk ink;
  final Rect view;
  final _gradients = <String, Box>{};
  final _markers = <String, Box>{};
  final _drawing = <Box>{};

  void paint(Canvas canvas, Rect rect, {bool clipped = true}) {
    canvas.save();
    if (clipped) canvas.clipRect(rect);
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
            _path(canvas, box, pathOf(box), alpha);
            if (marked(box)) _marks(canvas, box);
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
      final place = markerPlace(marker, shape, joint, side);
      if (place == null || !_drawing.add(marker)) continue;
      final (matrix, view) = place;
      canvas
        ..save()
        ..transform(matrix.storage);
      if (marker.clips) canvas.clipRect(view);
      canvas.transform(svgMatrix(marker, view).storage);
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
      line = ink.dashed(path, [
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
    final tint = colour.withValues(
      alpha: colour.a * alpha * style.n('fill-opacity', 1),
    );
    final painter = TextPainter(
      text: TextSpan(
        children: [
          for (final (text, font) in style.spans(words, ink.fonts, ink: tint))
            TextSpan(text: text, style: font),
        ],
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
}

final class SvgDrawing implements Drawing {
  SvgDrawing(this._svg, this._ink);

  final Box _svg;
  final AppInk _ink;
  late final _painter = SvgPainter(_svg, _ink);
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
