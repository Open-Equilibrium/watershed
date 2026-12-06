import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/material.dart';

import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'app_view.dart';

const _shapeKinds = {'Rect', 'Circle', 'Line', 'Path', 'Label'};

double _number(Object? value) => value is num ? value.toDouble() : 0;

class AppDrawing extends StatelessWidget {
  const AppDrawing({super.key, required this.node, required this.send});

  final Map<String, Object?> node;
  final AppSend send;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final props = node['props']! as Map<String, Object?>;
    final width = _number(props['width']);
    final height = _number(props['height']);
    final shapes = [
      for (final child in (node['children'] as List?) ?? const [])
        if (child is Map && _shapeKinds.contains(child['type']))
          _Shape(
            child['type']! as String,
            child['props']! as Map<String, Object?>,
          ),
    ];
    return LayoutBuilder(
      builder: (context, box) {
        final scale = math.min(box.maxWidth, width) / width;
        return SizedBox(
          width: width * scale,
          height: height * scale,
          child: Stack(
            children: [
              Positioned.fill(
                child: CustomPaint(painter: _DrawingPainter(shapes, ws, scale)),
              ),
              Positioned.fill(
                child: GestureDetector(
                  behavior: HitTestBehavior.opaque,
                  onTapUp: (details) {
                    final point = details.localPosition / scale;
                    for (final shape in shapes.reversed) {
                      final press = shape.press;
                      if (press != null && shape.hits(point, ws)) {
                        send(press, null);
                        return;
                      }
                    }
                  },
                ),
              ),
              for (final shape in shapes)
                if (shape.press != null || shape.label != null)
                  _target(shape, ws, scale, send),
            ],
          ),
        );
      },
    );
  }

  Widget _target(_Shape shape, WsPalette ws, double scale, AppSend send) {
    final bounds = shape.bounds(ws);
    final press = shape.press;
    return Positioned(
      left: bounds.left * scale,
      top: bounds.top * scale,
      width: bounds.width * scale,
      height: bounds.height * scale,
      child: press == null
          ? Semantics(label: shape.label, child: const SizedBox.expand())
          : _Press(label: shape.label, onPress: () => send(press, null)),
    );
  }
}

class _Press extends StatefulWidget {
  const _Press({required this.label, required this.onPress});

  final String? label;
  final VoidCallback onPress;

  @override
  State<_Press> createState() => _PressState();
}

class _PressState extends State<_Press> {
  var _focused = false;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Semantics(
      button: true,
      label: widget.label,
      onTap: widget.onPress,
      child: Actions(
        actions: {
          ActivateIntent: CallbackAction<ActivateIntent>(
            onInvoke: (_) {
              widget.onPress();
              return null;
            },
          ),
        },
        child: Focus(
          onFocusChange: (focused) => setState(() => _focused = focused),
          child: IgnorePointer(
            child: _focused
                ? DecoratedBox(
                    key: const Key('shape focus'),
                    decoration: BoxDecoration(
                      border: Border.all(
                        color: ws.focus,
                        width: WsMetrics.focusWidth,
                      ),
                    ),
                    child: const SizedBox.expand(),
                  )
                : const SizedBox.expand(),
          ),
        ),
      ),
    );
  }
}

class _Shape {
  const _Shape(this.kind, this.props);

  final String kind;
  final Map<String, Object?> props;

  int? get press => handlerOf(props, 'onPress');

  String? get label => props['label'] as String?;

  double number(String name) => _number(props[name]);

  Offset point(String x, String y) => Offset(number(x), number(y));

  Color colour(WsPalette ws, Color fallback) =>
      toneOf(ws, props['color'], fallback);

  Color? paint(WsPalette ws, String name) =>
      props[name] == null ? null : toneOf(ws, props[name], ws.text);

  bool get fillsByDefault => kind == 'Rect' || kind == 'Circle';

  TextPainter text(WsPalette ws) => TextPainter(
    text: TextSpan(
      text: props['text'] as String? ?? '',
      style: appType(
        WsMetrics.fsSmall,
        WsMetrics.lhSmall,
        color: colour(ws, ws.text),
      ),
    ),
    textDirection: TextDirection.ltr,
  )..layout();

  List<(List<Offset>, bool)> get subpaths =>
      _subpaths(props['d'] as String? ?? '');

  Rect bounds(WsPalette ws) => switch (kind) {
    'Rect' => Rect.fromLTWH(
      number('x'),
      number('y'),
      number('width'),
      number('height'),
    ),
    'Circle' => Rect.fromCircle(center: point('cx', 'cy'), radius: number('r')),
    'Line' => Rect.fromPoints(
      point('x1', 'y1'),
      point('x2', 'y2'),
    ).inflate(_slop),
    'Path' => _pathBounds(subpaths),
    _ => Rect.fromLTWH(
      number('x'),
      number('y'),
      text(ws).width,
      text(ws).height,
    ),
  };

  bool hits(Offset point, WsPalette ws) => switch (kind) {
    'Rect' => bounds(ws).contains(point),
    'Circle' => (point - this.point('cx', 'cy')).distance <= number('r'),
    'Line' =>
      _segmentDistance(point, this.point('x1', 'y1'), this.point('x2', 'y2')) <=
          _slop,
    'Path' => [
      for (final (points, closed) in subpaths)
        _polylineHits(point, points, closed),
    ].any((hit) => hit),
    _ => bounds(ws).contains(point),
  };
}

const _slop = WsMetrics.space2;

Rect _pathBounds(List<(List<Offset>, bool)> subpaths) {
  final points = [for (final (points, _) in subpaths) ...points];
  if (points.isEmpty) return Rect.zero;
  var left = points.first.dx;
  var top = points.first.dy;
  var right = left;
  var bottom = top;
  for (final point in points) {
    left = math.min(left, point.dx);
    top = math.min(top, point.dy);
    right = math.max(right, point.dx);
    bottom = math.max(bottom, point.dy);
  }
  return Rect.fromLTRB(left, top, right, bottom).inflate(_slop);
}

bool _polylineHits(Offset point, List<Offset> points, bool closed) {
  for (var index = 1; index < points.length; index++) {
    if (_segmentDistance(point, points[index - 1], points[index]) <= _slop) {
      return true;
    }
  }
  return closed &&
      points.length > 1 &&
      _segmentDistance(point, points.last, points.first) <= _slop;
}

double _segmentDistance(Offset point, Offset start, Offset end) {
  final along = end - start;
  final length = along.distanceSquared;
  final t = length == 0
      ? 0.0
      : ((point - start).dx * along.dx + (point - start).dy * along.dy) /
            length;
  return (point - (start + along * t.clamp(0.0, 1.0))).distance;
}

List<(List<Offset>, bool)> _subpaths(String d) {
  final tokens = d
      .split(RegExp(r'[\s,]+'))
      .where((token) => token.isNotEmpty)
      .toList();
  final result = <(List<Offset>, bool)>[];
  var index = 0;
  double coordinate(int at) =>
      at < tokens.length ? double.tryParse(tokens[at]) ?? 0 : 0;
  while (index < tokens.length) {
    switch (tokens[index]) {
      case 'M':
        result.add((
          [Offset(coordinate(index + 1), coordinate(index + 2))],
          false,
        ));
        index += 3;
      case 'L':
        if (result.isNotEmpty) {
          result.last.$1.add(
            Offset(coordinate(index + 1), coordinate(index + 2)),
          );
        }
        index += 3;
      case 'Z':
        if (result.isNotEmpty) {
          result[result.length - 1] = (result.last.$1, true);
        }
        index += 1;
      default:
        index += 1;
    }
  }
  return result;
}

ui.Path _polyline(List<Offset> points, double scale, bool closed) {
  final path = ui.Path();
  for (var index = 0; index < points.length; index++) {
    final at = points[index] * scale;
    if (index == 0) {
      path.moveTo(at.dx, at.dy);
    } else {
      path.lineTo(at.dx, at.dy);
    }
  }
  if (closed) path.close();
  return path;
}

class _DrawingPainter extends CustomPainter {
  _DrawingPainter(this.shapes, this.ws, this.scale);

  final List<_Shape> shapes;
  final WsPalette ws;
  final double scale;

  @override
  void paint(Canvas canvas, Size size) {
    for (final shape in shapes) {
      final given = shape.paint(ws, 'fill');
      final outline = shape.paint(ws, 'stroke');
      final none = given == null && outline == null;
      final fill = given ?? (none && shape.fillsByDefault ? ws.data1 : null);
      final stroke =
          outline ?? (none && !shape.fillsByDefault ? ws.data1 : null);
      final fillPaint = fill == null ? null : (Paint()..color = fill);
      final strokePaint = stroke == null
          ? null
          : (Paint()
              ..color = stroke
              ..style = PaintingStyle.stroke
              ..strokeWidth = WsMetrics.focusWidth);
      switch (shape.kind) {
        case 'Rect':
          final rect = Rect.fromLTWH(
            shape.number('x') * scale,
            shape.number('y') * scale,
            shape.number('width') * scale,
            shape.number('height') * scale,
          );
          if (fillPaint != null) canvas.drawRect(rect, fillPaint);
          if (strokePaint != null) canvas.drawRect(rect, strokePaint);
        case 'Circle':
          final centre = shape.point('cx', 'cy') * scale;
          final radius = shape.number('r') * scale;
          if (fillPaint != null) canvas.drawCircle(centre, radius, fillPaint);
          if (strokePaint != null) {
            canvas.drawCircle(centre, radius, strokePaint);
          }
        case 'Line':
          if (strokePaint != null) {
            canvas.drawLine(
              shape.point('x1', 'y1') * scale,
              shape.point('x2', 'y2') * scale,
              strokePaint,
            );
          }
        case 'Path':
          for (final (points, closed) in shape.subpaths) {
            if (fillPaint != null) {
              canvas.drawPath(_polyline(points, scale, true), fillPaint);
            }
            if (strokePaint != null) {
              canvas.drawPath(_polyline(points, scale, closed), strokePaint);
            }
          }
        default:
          shape.text(ws).paint(canvas, shape.point('x', 'y') * scale);
      }
    }
  }

  @override
  bool shouldRepaint(_DrawingPainter old) =>
      !identical(old.shapes, shapes) || old.ws != ws || old.scale != scale;
}
