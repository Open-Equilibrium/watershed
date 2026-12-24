import 'dart:math' as math;

import 'package:flutter/painting.dart';
import 'package:vector_math/vector_math_64.dart' show Matrix4;

import 'css_box.dart';
import 'css_path.dart';
import 'css_svg_shape.dart';
import 'css_value.dart';

const _pointed = {'path', 'line', 'polyline', 'polygon'};

const markerSides = ['marker-start', 'marker-mid', 'marker-end'];

bool marked(Box shape) =>
    _pointed.contains(shape.tag) &&
    markerSides.any((name) => shape.style.map[name] is Json);

String? _markerOf(Box shape, String side) => switch (shape.style.map[side]) {
  {'id': final String id} => id,
  _ => null,
};

Iterable<(String, Joint, String)> markersOn(Box shape) sync* {
  final joints = _jointsOf(shape);
  for (final side in markerSides) {
    final id = _markerOf(shape, side);
    if (id == null || joints.isEmpty) continue;
    final places = switch (side) {
      'marker-start' => [joints.first],
      'marker-end' => [joints.last],
      _ => joints.skip(1).take(math.max(0, joints.length - 2)),
    };
    for (final joint in places) {
      yield (id, joint, side);
    }
  }
}

List<Joint> _jointsOf(Box shape) {
  final made = Joints();
  double at(String name) => number(shape.props[name]);
  switch (shape.tag) {
    case 'path':
      svgPath(
        '${shape.style.map['d'] ?? shape.props['d'] ?? ''}',
        joints: made,
      );
    case 'line':
      made
        ..start(at('x1'), at('y1'))
        ..step([Offset(at('x2'), at('y2'))]);
    default:
      final points = pointsOf(shape);
      if (points.isEmpty) break;
      made.start(points.first.dx, points.first.dy);
      for (final point in points.skip(1)) {
        made.step([point]);
      }
      if (shape.tag == 'polygon') made.close();
  }
  return made.found;
}

double _turn(Box marker, Joint joint, String side) {
  final orient = '${marker.props['orient'] ?? 0}';
  if (!orient.startsWith('auto')) {
    return number(orient.replaceFirst('deg', '')) * math.pi / 180;
  }
  final (into, out) = (joint.arrives?.direction, joint.leaves?.direction);
  var from = into ?? out ?? 0;
  final to = out ?? from;
  if ((from - to).abs() > math.pi) from += 2 * math.pi;
  final backwards = orient == 'auto-start-reverse' && side == 'marker-start';
  return (from + to) / 2 + (backwards ? math.pi : 0);
}

(Matrix4, Rect)? markerPlace(
  Box marker,
  Box shape,
  Joint joint,
  String side,
  Size view,
) {
  final tile = Rect.fromLTWH(
    0,
    0,
    number(marker.props['markerWidth'], 3),
    number(marker.props['markerHeight'], 3),
  );
  final scale = marker.props['markerUnits'] == 'userSpaceOnUse'
      ? 1.0
      : strokeOf(shape, view);
  if (tile.isEmpty || scale <= 0) return null;
  final inner = svgMatrix(marker, tile);
  final origin = MatrixUtils.transformPoint(
    inner,
    Offset(number(marker.props['refX']), number(marker.props['refY'])),
  );
  final matrix = Matrix4.translationValues(joint.at.dx, joint.at.dy, 0)
    ..rotateZ(_turn(marker, joint, side))
    ..scaleByDouble(scale, scale, 1, 1)
    ..translateByDouble(-origin.dx, -origin.dy, 0, 1);
  return (matrix, tile);
}
