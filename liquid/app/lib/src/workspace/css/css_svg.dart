import 'dart:math' as math;

import 'package:flutter/painting.dart';
import 'package:vector_math/vector_math_64.dart' show Matrix4;

import 'css_box.dart';
import 'css_ink.dart';
import 'css_replaced.dart';
import 'css_shape.dart';
import 'css_sharp.dart';
import 'css_svg_effects.dart';
import 'css_svg_marker.dart';
import 'css_svg_paint.dart';
import 'css_svg_place.dart';
import 'css_svg_shape.dart';
import 'css_svg_text.dart';
import 'css_value.dart';

const _black = Color(0xff000000);
const _crisp = {'crispedges', 'optimizespeed'};

final class SvgPainter(
  final Box svg,
  final TextShaper shaper, {
  Rect? view,
  final Offset away = .zero,
}) {
  this : view = view ?? viewOf(svg);

  Rect view;
  var _solid = false;
  var _grown = 1.0;
  late final _servers = SvgServers(ink, _shape);
  late final effects = SvgEffects(ink, _shape, _silhouette);
  final _drawing = <Box>{};
  Matrix4? _root;
  ({Box shape, Rect bounds, Matrix4 at})? _context;

  AppInk get ink => shaper.ink;

  void paint(Canvas canvas, Rect rect, {bool clipped = true, RRect? shape}) {
    _solid = false;
    _context = null;
    _drawing.clear();
    effects.rest();
    _servers.rest();
    canvas.save();
    if (shape != null) {
      canvas.clipRRect(shape);
    } else if (clipped) {
      canvas.clipRect(rect);
    }
    _root = .fromFloat64List(canvas.getTransform());
    canvas.transform(svgMatrix(svg, rect).storage);
    for (final child in svg.children) {
      _shape(canvas, child);
    }
    canvas.restore();
  }

  void _silhouette(Canvas canvas, Box box) {
    _solid = true;
    _shape(canvas, box);
    _solid = false;
  }

  void _shape(Canvas canvas, Box box) {
    final style = box.style;
    if (undrawnShapes.contains(box.tag) || style.display == 'none') return;
    _grown = math.max(_density(canvas), 1e-3);
    final matrix = shapeMatrix(box, view, worded: _worded);
    final dressed = SvgEffects.on(box);
    final grouped =
        !_solid &&
        (style.opacity < 1 &&
                (box.children.isNotEmpty ||
                    dressed ||
                    strokes(box) && fills(box) ||
                    marked(box)) ||
            style.blend != null);
    if (matrix != null) {
      canvas
        ..save()
        ..transform(matrix.storage);
    }
    void whole() {
      final alpha = grouped || _solid ? 1.0 : style.opacity;
      if (!dressed) return _drawn(canvas, box, alpha);
      final bounds = _bounds(box) ?? .zero;
      effects.dress(canvas, box, (
        bounds: bounds,
        view: view,
        place: null,
      ), () => _drawn(canvas, box, alpha));
    }

    if (grouped) {
      final paint = Paint()
        ..color = .fromRGBO(0, 0, 0, style.opacity)
        ..blendMode = style.blend ?? .srcOver;
      canvas.saveLayer(null, paint);
      whole();
      canvas.restore();
    } else {
      whole();
    }
    if (matrix != null) canvas.restore();
  }

  void _drawn(Canvas canvas, Box box, double alpha) {
    switch (box.tag) {
      case 'text':
        _text(canvas, box, alpha);
      case 'g' || 'use':
        for (final child in box.children) {
          _shape(canvas, child);
        }
      case 'svg':
        _nested(canvas, box);
      default:
        if (box.style.visible) {
          _path(canvas, box, shapeOf(box, view.size), alpha);
        }
    }
  }

  void _nested(Canvas canvas, Box box) {
    final outer = view;
    final inner = innerView(box, outer);
    if (inner.port.isEmpty) return;
    canvas.save();
    if (box.clips) canvas.clipRect(inner.port);
    canvas.transform(inner.matrix.storage);
    view = inner.view;
    try {
      for (final child in box.children) {
        _shape(canvas, child);
      }
    } finally {
      view = outer;
    }
    canvas.restore();
  }

  Rect? _bounds(Box box) => boundsOf(box, view, _worded);

  Rect _worded(Box text) =>
      SvgText(shaper, text, view.size, scale: _grown).bounds;

  void _marks(Canvas canvas, Box shape) {
    final outer = _context;
    _context = (
      shape: shape,
      bounds: shapeOf(shape, view.size).bounds,
      at: .fromFloat64List(canvas.getTransform()),
    );
    for (final (id, joint, side) in markersOn(shape)) {
      final marker = shapeNamed(shape, id, 'marker');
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
    _context = outer;
  }

  Paint? _paint(
    Canvas canvas,
    Box owner,
    Object? source,
    Rect bounds,
    double alpha, [
    Color? fallback,
  ]) {
    if (source == 'none') return null;
    if (source == 'context-fill' || source == 'context-stroke') {
      final context = _context;
      if (context == null) return null;
      final side = '$source'.substring('context-'.length);
      _context = null;
      final paint = _paint(
        canvas,
        context.shape,
        context.shape.style.map[side],
        context.bounds,
        alpha,
        side == 'fill' ? _black : null,
      );
      _context = context;
      return paint;
    }
    if (source case {'id': final id}) {
      final server = shapeNamed(owner, id, null);
      if (server == null) return null;
      final shader = _servers.shader(server, bounds, view, _density(canvas));
      if (shader == null) return null;
      return Paint()
        ..shader = shader
        ..color = .fromRGBO(0, 0, 0, alpha);
    }
    final colour = colourOf(source) ?? fallback;
    if (colour == null) return null;
    return Paint()..color = colour.withValues(alpha: colour.a * alpha);
  }

  double _density(Canvas canvas) {
    final space = ink.upright(canvas.getTransform());
    return space.scale * space.grow;
  }

  Paint? _filled(Canvas canvas, Box box, Rect bounds, double alpha) => _solid
      ? Paint()
      : _paint(
          canvas,
          box,
          box.style.map['fill'],
          bounds,
          alpha * box.style.n('fill-opacity', 1),
          _black,
        );

  Paint? _stroked(Canvas canvas, Box box, Rect bounds, double alpha) {
    final style = box.style;
    final width = strokeOf(box, view.size);
    if (width <= 0 || _solid) return null;
    final stroke = _paint(
      canvas,
      box,
      style.map['stroke'],
      bounds,
      alpha * style.n('stroke-opacity', 1),
    );
    return stroke
      ?..style = .stroke
      ..strokeWidth = width
      ..strokeMiterLimit = style.n('stroke-miterlimit', 4)
      ..strokeCap = switch (style.str('stroke-linecap')) {
        'round' => .round,
        'square' => .square,
        _ => .butt,
      }
      ..strokeJoin = switch (style.str('stroke-linejoin')) {
        'round' => .round,
        'bevel' => .bevel,
        _ => .miter,
      };
  }

  void _path(Canvas canvas, Box box, ShapePath shape, double alpha) {
    final path = shape.path;
    final bounds = shape.bounds;
    final crisp = _crisp.contains(box.style.str('shape-rendering'));
    for (final name in paintOrder(box.style)) {
      switch (name) {
        case 'fill' when box.tag != 'line':
          final fill = _filled(canvas, box, bounds, alpha);
          if (fill == null) continue;
          fill.isAntiAlias = !crisp;
          final straight = sharpBox(box) || fill.shader != null && framed(path);
          if (straight && fillSharp(canvas, bounds, fill, away: away)) {
            continue;
          }
          if (!lineOnly(path)) canvas.drawPath(path, fill);
        case 'stroke':
          final stroke = _stroked(canvas, box, bounds, alpha);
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
    var hair = stroke.isAntiAlias && thinned(canvas, stroke);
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
      line = ink.dashed(
        path,
        [for (final dash in pattern) dash * scale],
        resolve(style.map['stroke-dashoffset'], basis) * scale,
        grainOf(canvas),
      );
    }
    final bands = stroke.shader == null ? straightLines(line, stroke) : null;
    if (bands != null && _upright(canvas)) {
      final fill = Paint()
        ..color = stroke.color
        ..isAntiAlias = stroke.isAntiAlias;
      for (final band in bands) {
        if (!fillSharp(canvas, band, fill, away: away)) {
          canvas.drawRect(band, fill);
        }
      }
      return;
    }
    if (sharpBox(box) &&
        pattern.isEmpty &&
        style.n('stroke-miterlimit', 4) > math.sqrt2) {
      final frame = straightFrame(line, stroke);
      if (frame != null &&
          fillSharp(
            canvas,
            frame.outer,
            stroke,
            hole: frame.inner,
            away: away,
          )) {
        return;
      }
    }
    if (!stroke.isAntiAlias) hair = thinned(canvas, stroke);
    if (hair && box.tag == 'circle' && pattern.isEmpty) {
      canvas.drawPath(
        ringOf(line.getBounds(), stroke.strokeWidth),
        stroke..style = .fill,
      );
      return;
    }
    if (leaningLines(line, stroke, hair: hair) case final lines?) {
      canvas.drawPath(lines, stroke..style = .fill);
      return;
    }
    canvas.drawPath(line, stroke);
  }

  bool _upright(Canvas canvas) {
    final m = canvas.getTransform();
    return m[1] == 0 && m[4] == 0;
  }

  void _text(Canvas canvas, Box box, double alpha) {
    final text = SvgText(
      shaper,
      box,
      view.size,
      scale: math.max(_density(canvas), 1e-3),
      away: away,
    );
    box.shapeCache = text;
    text.paint(canvas, (owner, name, bounds) {
      var clear = alpha;
      for (var up = owner; !identical(up, box); up = up.parent!) {
        clear *= up.style.opacity;
      }
      return switch (name) {
        'fill' => _filled(canvas, owner, bounds, clear),
        'stroke' => _stroked(canvas, owner, bounds, clear),
        _ => null,
      };
    });
  }
}

final class SvgDrawing(
  final Box _svg,
  final AppInk _ink, {
  final TextShaper? _shaper,
  final Offset _away = .zero,
}) implements Drawing {
  late final _painter = SvgPainter(
    _svg,
    _shaper ?? TextShaper(_ink),
    away: _away,
  );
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
