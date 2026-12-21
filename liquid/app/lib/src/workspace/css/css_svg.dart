import 'package:flutter/painting.dart';
import 'package:vector_math/vector_math_64.dart' show Matrix4;

import 'css_box.dart';
import 'css_filter.dart';
import 'css_ink.dart';
import 'css_svg_filter.dart';
import 'css_svg_marker.dart';
import 'css_svg_paint.dart';
import 'css_svg_shape.dart';
import 'css_value.dart';

const _black = Color(0xff000000);
const _crisp = {'crispEdges', 'optimizeSpeed'};

final class SvgPainter {
  SvgPainter(this.svg, this.ink) : view = viewOf(svg) {
    for (final box in svg.all) {
      if (box.props['id'] case final Object id
          when undrawnShapes.contains(box.tag)) {
        _named['$id'] = box;
      }
    }
  }

  final Box svg;
  final AppInk ink;
  final Rect view;
  late final _servers = SvgServers(ink, view, _shape);
  final _named = <String, Box>{};
  final _drawing = <Box>{};
  Matrix4 _root = Matrix4.identity();
  ({Box shape, Rect bounds, Matrix4 at})? _context;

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
    final filter = imageFilter(style.filters);
    final graph = style.filters.isEmpty
        ? _find(filterNamed(box), 'filter')
        : null;
    final grouped =
        style.opacity < 1 &&
            (box.children.isNotEmpty ||
                strokes(box) && fills(box) ||
                marked(box)) ||
        filter != null ||
        graph != null ||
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

    if (graph == null) {
      draw();
    } else {
      final space = (bounds: _bounds(box) ?? Rect.zero, view: view);
      paintFiltered(canvas, ink, graph, space, draw);
    }
    if (grouped) canvas.restore();
    if (matrix != null) canvas.restore();
  }

  Rect? _bounds(Box box) {
    if (undrawnShapes.contains(box.tag) || box.style.display == 'none') {
      return null;
    }
    if (box.tag == 'text') return _words(box)?.bounds;
    if (box.tag != 'g') return pathOf(box).getBounds();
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
      bounds: pathOf(shape).getBounds(),
      at: Matrix4.fromFloat64List(canvas.getTransform()),
    );
    for (final (id, joint, side) in markersOn(shape)) {
      final marker = _find(id, 'marker');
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

  double _density(Canvas canvas) =>
      ink.ratio *
      Matrix4.fromFloat64List(canvas.getTransform()).getMaxScaleOnAxis();

  void _path(Canvas canvas, Box box, Path path, double alpha) {
    final style = box.style;
    final bounds = path.getBounds();
    final fill = box.tag == 'line'
        ? null
        : _paint(
            canvas,
            style.map['fill'],
            bounds,
            alpha * style.n('fill-opacity', 1),
            _black,
          );
    final smooth = !_crisp.contains(handedDown(box, 'shapeRendering'));
    if (fill != null) canvas.drawPath(path, fill..isAntiAlias = smooth);
    final stroke = _paint(
      canvas,
      style.map['stroke'],
      bounds,
      alpha * style.n('stroke-opacity', 1),
    );
    final width = style.n('stroke-width', 1);
    if (stroke == null || width <= 0) return;
    stroke
      ..style = PaintingStyle.stroke
      ..isAntiAlias = smooth
      ..strokeWidth = width
      ..strokeMiterLimit = number(handedDown(box, 'strokeMiterlimit'), 4)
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
    if (box.props['vectorEffect'] != 'non-scaling-stroke') {
      canvas.drawPath(line, stroke);
      return;
    }
    final back = Matrix4.tryInvert(_root);
    final now = back?..multiply(Matrix4.fromFloat64List(canvas.getTransform()));
    final undo = now == null ? null : Matrix4.tryInvert(now);
    if (undo == null) return;
    canvas
      ..save()
      ..transform(undo.storage)
      ..drawPath(line.transform(now!.storage), stroke)
      ..restore();
  }

  void _text(Canvas canvas, Box box, double alpha) {
    final words = _words(box);
    if (words == null) return;
    final style = box.style;
    void draw(Paint? paint) {
      if (paint == null) return;
      final painter = _words(box, paint)!.painter;
      painter.paint(canvas, words.bounds.topLeft);
      painter.dispose();
    }

    draw(
      _paint(
        canvas,
        style.map['fill'],
        words.bounds,
        alpha * style.n('fill-opacity', 1),
        _black,
      ),
    );
    final width = style.n('stroke-width', 1);
    if (strokes(box) && width > 0) {
      draw(
        _paint(
            canvas,
            style.map['stroke'],
            words.bounds,
            alpha * style.n('stroke-opacity', 1),
          )
          ?..style = PaintingStyle.stroke
          ..strokeWidth = width
          ..strokeMiterLimit = 4,
      );
    }
    words.painter.dispose();
  }

  ({TextPainter painter, Rect bounds})? _words(Box box, [Paint? paint]) {
    final style = box.style;
    final words = [
      for (final child in box.children)
        if (child.tag == '#text') '${child.props['text']}',
    ].join().replaceAll(RegExp(r'\s+'), ' ').trim();
    if (words.isEmpty) return null;
    final font = style.text(ink.fonts, ink: paint?.color ?? _black);
    final plain =
        paint == null ||
        paint.shader == null && paint.style == PaintingStyle.fill;
    final painter = TextPainter(
      text: TextSpan(
        text: words,
        style: plain ? font : font.copyWith(foreground: paint),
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
    final at = Offset(
      number(box.props['x']) + number(box.props['dx']) - back,
      number(box.props['y']) + number(box.props['dy']) - up,
    );
    return (painter: painter, bounds: at & painter.size);
  }
}
