import 'package:flutter/painting.dart';
import 'package:vector_math/vector_math_64.dart' show Matrix4;

import 'css_box.dart';
import 'css_filter.dart';
import 'css_ink.dart';
import 'css_replaced.dart';
import 'css_shape.dart';
import 'css_svg_filter.dart';
import 'css_svg_marker.dart';
import 'css_svg_paint.dart';
import 'css_svg_shape.dart';
import 'css_svg_text.dart';
import 'css_value.dart';

const _black = Color(0xff000000);
const _crisp = {'crispedges', 'optimizespeed'};

final class SvgPainter {
  SvgPainter(this.svg, this.shaper) : view = viewOf(svg) {
    for (final box in svg.all) {
      if (box.props['id'] case final Object id
          when undrawnShapes.contains(box.tag)) {
        _named['$id'] = box;
      }
    }
  }

  final Box svg;
  final TextShaper shaper;
  final Rect view;
  late final _servers = SvgServers(ink, view, _shape);
  final _named = <String, Box>{};
  final _drawing = <Box>{};
  Matrix4? _root;
  ({Box shape, Rect bounds, Matrix4 at})? _context;

  AppInk get ink => shaper.ink;

  Box? _find(String? id, String tag) => switch (_named[id]) {
    final box? when box.tag == tag => box,
    _ => null,
  };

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
    final graph = style.filters.isEmpty
        ? _find(filterNamed(box), 'filter')
        : null;
    final grouped =
        style.opacity < 1 &&
            (box.children.isNotEmpty ||
                strokes(box) && fills(box) ||
                marked(box)) ||
        filters ||
        graph != null ||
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

    void whole() {
      if (graph == null) return draw();
      final space = (bounds: _bounds(box) ?? Rect.zero, view: view);
      paintFiltered(canvas, ink, graph, space, draw);
    }

    if (grouped) {
      final space = ink.upright(canvas.getTransform());
      final paint = Paint()
        ..color = Color.fromRGBO(0, 0, 0, style.opacity)
        ..blendMode = style.blend ?? BlendMode.srcOver;
      if (filters) paint.imageFilter = imageFilter(style.filters, space);
      space.layer(canvas, paint, whole);
    } else {
      whole();
    }
    if (matrix != null) canvas.restore();
  }

  Rect? _bounds(Box box) {
    if (undrawnShapes.contains(box.tag) || box.style.display == 'none') {
      return null;
    }
    if (box.tag == 'text') return SvgText(shaper, box, view.size).bounds;
    if (box.tag != 'g') return pathOf(box, view.size).getBounds();
    Rect? whole;
    for (final child in box.children) {
      var part = _bounds(child);
      if (part == null) continue;
      if (shapeMatrix(child, view) case final matrix?) {
        part = MatrixUtils.transformRect(matrix, part);
      }
      whole = whole?.expandToInclude(part) ?? part;
    }
    return whole;
  }

  void _marks(Canvas canvas, Box shape) {
    final outer = _context;
    _context = (
      shape: shape,
      bounds: pathOf(shape, view.size).getBounds(),
      at: Matrix4.fromFloat64List(canvas.getTransform()),
    );
    for (final (id, joint, side) in markersOn(shape)) {
      final marker = _find(id, 'marker');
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
        context.shape.style.map[side],
        context.bounds,
        alpha,
        side == 'fill' ? _black : null,
      );
      _context = context;
      return paint;
    }
    if (source case {'id': final id}) {
      final server = _named['$id'];
      if (server == null) return null;
      final shader = _servers.shader(server, bounds, _density(canvas));
      if (shader == null) return null;
      return Paint()
        ..shader = shader
        ..color = Color.fromRGBO(0, 0, 0, alpha);
    }
    final colour = colourOf(source) ?? fallback;
    if (colour == null) return null;
    return Paint()..color = colour.withValues(alpha: colour.a * alpha);
  }

  double _density(Canvas canvas) {
    final space = ink.upright(canvas.getTransform());
    return space.scale * space.grow;
  }

  Paint? _filled(Canvas canvas, Box box, Rect bounds, double alpha) => _paint(
    canvas,
    box.style.map['fill'],
    bounds,
    alpha * box.style.n('fill-opacity', 1),
    _black,
  );

  Paint? _stroked(Canvas canvas, Box box, Rect bounds, double alpha) {
    final style = box.style;
    final width = strokeOf(box, view.size);
    if (width <= 0) return null;
    final stroke = _paint(
      canvas,
      style.map['stroke'],
      bounds,
      alpha * style.n('stroke-opacity', 1),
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
    final crisp = _crisp.contains(box.style.str('shape-rendering'));
    for (final name in paintOrder(box.style)) {
      switch (name) {
        case 'fill' when box.tag != 'line':
          final fill = _filled(canvas, box, bounds, alpha);
          if (fill != null) canvas.drawPath(path, fill..isAntiAlias = !crisp);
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
        'fill' => _filled(canvas, box, bounds, alpha),
        'stroke' => _stroked(canvas, box, bounds, alpha),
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
