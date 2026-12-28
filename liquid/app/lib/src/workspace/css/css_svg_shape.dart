import 'dart:math' as math;

import 'package:flutter/painting.dart';
import 'package:vector_math/vector_math_64.dart' show Matrix4;

import 'css_border.dart';
import 'css_box.dart';
import 'css_metered.dart';
import 'css_path.dart';
import 'css_reach.dart';
import 'css_style.dart';
import 'css_value.dart';

Rect? viewBoxOf(Box svg) {
  final parts = numbers('${svg.props['viewBox'] ?? ''}');
  if (parts.length != 4 || parts.any((part) => part.isNaN)) return null;
  return .fromLTWH(parts[0], parts[1], parts[2], parts[3]);
}

Rect viewOf(Box svg) =>
    viewBoxOf(svg) ?? Offset.zero & svg.size / svg.style.zoom;

Matrix4 svgMatrix(Box svg, Rect rect) {
  final view = viewBoxOf(svg);
  final matrix = Matrix4.translationValues(rect.left, rect.top, 0);
  if (view == null || view.isEmpty) {
    return matrix..scaleByDouble(svg.style.zoom, svg.style.zoom, 1, 1);
  }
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

Rect _portOf(Box box, Size view) {
  double at(String name, double basis, double usual) =>
      givenLength(box, name, view) ?? usual * basis;
  return .fromLTWH(
    at('x', view.width, 0),
    at('y', view.height, 0),
    math.max(0, at('width', view.width, 1)),
    math.max(0, at('height', view.height, 1)),
  );
}

({Rect port, Matrix4 matrix, Rect view}) innerView(Box svg, Rect view) {
  final port = _portOf(svg, view.size);
  return (
    port: port,
    matrix: svgMatrix(svg, port),
    view: viewBoxOf(svg) ?? Offset.zero & port.size,
  );
}

const undrawnShapes = {
  'defs',
  'linearGradient',
  'radialGradient',
  'stop',
  'marker',
  'pattern',
  'filter',
  'title',
  'desc',
  'symbol',
  'clipPath',
  'mask',
};

bool undrawn(Box box) =>
    undrawnShapes.contains(box.tag) || box.style.display == 'none';

const wordedShapes = {'text', 'tspan', 'textPath'};

const outlinedShapes = {
  'path',
  'rect',
  'circle',
  'ellipse',
  'line',
  'polyline',
  'polygon',
};

Box? shapeNamed(Box from, Object? id, String? tag) {
  final found = from.top.named['$id'];
  if (found == null || !found.shape || tag != null && found.tag != tag) {
    return null;
  }
  for (Box? up = found; up != null; up = up.parent) {
    if (up.style.display == 'none') return null;
  }
  return found;
}

Rect unitRect(Box box, String units, Rect bounds, Rect view, Rect fallback) {
  final user = box.props[units] == 'userSpaceOnUse';
  double at(String name, double other, double basis) =>
      lengthOf(box.props[name] ?? '${other * 100}%', user ? basis : 1);
  final area = Rect.fromLTWH(
    at('x', fallback.left, view.width),
    at('y', fallback.top, view.height),
    at('width', fallback.width, view.width),
    at('height', fallback.height, view.height),
  );
  if (user) return area;
  return .fromLTWH(
    bounds.left + area.left * bounds.width,
    bounds.top + area.top * bounds.height,
    area.width * bounds.width,
    area.height * bounds.height,
  );
}

Object? handedDown(Box shape, String name) {
  for (Box? box = shape; box != null; box = box.parent) {
    if (box.props[name] case final value?) return value;
    if (box.tag == 'svg') break;
  }
  return null;
}

bool strokes(Box box) =>
    box.style.map['stroke'] != null && box.style.map['stroke'] != 'none';

bool fills(Box box) => box.style.map['fill'] != 'none';

bool sameOutline(Box a, Box b) => const [
  ...['d', 'x', 'y', 'cx', 'cy', 'r', 'rx', 'ry', 'width', 'height'],
].every((name) => same(a.base.map[name], b.base.map[name]));

typedef ShapePath = ({Size view, CssStyle? moved, Path path, Rect bounds});

Path pathOf(Box box, Size view) => shapeOf(box, view).path;

ShapePath shapeOf(Box box, Size view) {
  final held = box.shapeCache;
  final shape =
      held is ShapePath && held.view == view && held.moved == box.moved
      ? held
      : _shapeOf(box, view);
  shape.path.fillType = box.style.str('fill-rule') == 'evenodd'
      ? .evenOdd
      : .nonZero;
  box.shapeCache = shape;
  return shape;
}

ShapePath _shapeOf(Box box, Size view) {
  final reach = box.tag == 'path' ? Reach() : null;
  final path = _pathOf(box, view, reach);
  final written = '${box.style.map['d'] ?? box.props['d'] ?? ''}'.length;
  Work.weigh(path, (written + '${box.props['points'] ?? ''}'.length) ~/ 32);
  return (
    view: view,
    moved: box.moved,
    path: path,
    bounds: reach?.box ?? path.getBounds(),
  );
}

List<Offset> pointsOf(Box box) {
  final parts = numbers('${box.props['points'] ?? ''}');
  return [
    for (var i = 0; i + 1 < parts.length; i += 2)
      Offset(number(parts[i]), number(parts[i + 1])),
  ];
}

double lengthOf(Object? raw, double basis, [double em = 16]) {
  final text = '${raw ?? ''}'.trim();
  double share(String unit) =>
      number(text.substring(0, text.length - unit.length));
  if (text.endsWith('%')) return share('%') / 100 * basis;
  if (text.endsWith('rem')) return share('rem') * 16;
  if (text.endsWith('em')) return share('em') * em;
  return number(raw);
}

double diagonal(Size size) =>
    math.sqrt((size.width * size.width + size.height * size.height) / 2);

double strokeOf(Box box, Size view) =>
    resolve(box.style.map['stroke-width'], diagonal(view), 1);

List<String> paintOrder(CssStyle style) {
  final order = style.list('paint-order');
  return order.isEmpty
      ? const ['fill', 'stroke', 'markers']
      : [for (final word in order) '$word'];
}

double? givenLength(Box box, String name, Size view) {
  final basis = switch (name) {
    'x' || 'x1' || 'x2' || 'cx' || 'rx' || 'width' => view.width,
    'y' || 'y1' || 'y2' || 'cy' || 'ry' || 'height' => view.height,
    _ => diagonal(view),
  };
  final own = box.style.map[name];
  if (own is num || own is List || own is Map) return resolve(own, basis);
  final raw = box.props[name];
  return raw == null || raw == 'auto'
      ? null
      : lengthOf(raw, basis, box.style.fontSize);
}

bool sharpBox(Box box) =>
    box.tag == 'rect' &&
    (givenLength(box, 'rx', .zero) ?? 0) <= 0 &&
    (givenLength(box, 'ry', .zero) ?? 0) <= 0;

Path _pathOf(Box box, Size view, Reach? reach) {
  double? given(String name) => givenLength(box, name, view);
  double at(String name) => given(name) ?? 0;
  switch (box.tag) {
    case 'path':
      return svgPath(
        '${box.style.map['d'] ?? box.props['d'] ?? ''}',
        reach: reach,
      );
    case 'rect':
      final (width, height) = (at('width'), at('height'));
      if (width <= 0 || height <= 0) return Path();
      final (rx, ry) = (given('rx'), given('ry'));
      final shape = RRect.fromRectAndRadius(
        .fromLTWH(at('x'), at('y'), width, height),
        .elliptical(
          math.min(math.max(0, rx ?? ry ?? 0), width / 2),
          math.min(math.max(0, ry ?? rx ?? 0), height / 2),
        ),
      );
      return box.style.list('stroke-dasharray').isEmpty
          ? (Path()..addRRect(shape))
          : roundPath(shape);
    case 'circle':
      return Path()..addOval(
        .fromCircle(center: Offset(at('cx'), at('cy')), radius: at('r')),
      );
    case 'ellipse':
      return Path()..addOval(
        .fromCenter(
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
      return Path()..addPolygon(pointsOf(box), box.tag == 'polygon');
    default:
      return Path();
  }
}
