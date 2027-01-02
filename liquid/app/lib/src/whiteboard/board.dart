import 'dart:math' as math;

import 'package:flutter/foundation.dart';
import 'package:flutter/painting.dart';
import 'package:perfect_freehand/perfect_freehand.dart';

import '../oval.dart';
import '../rust/api/drawing.dart';
import '../rust/api/media.dart';
import '../rust/third_party/liquid_core.dart';
import '../theme/tokens.g.dart';
import 'ink_geometry.dart';
import 'rough.dart';

const penSizes = [2.5, 4.0, 7.0];

const shapeWidths = [1.0, 2.0, 4.0];

const textSizes = [16.0, 20.0, 28.0, 40.0];

const textWidth = 240.0;

const noteSide = 160.0;

const boardOrigin = Offset(-20, -20);

const pictureSide = 480.0;

int pictureWidth(double pixels) {
  var width = 256;
  while (width < pixels && width < 4096) {
    width *= 2;
  }
  return width;
}

const handFont = 'Excalifont';

abstract final class InkName() {
  static const text = 'text';
  static const data1 = 'data-1';
  static const data2 = 'data-2';
  static const data3 = 'data-3';
  static const yellow = 'yellow';
  static const green = 'green';
  static const blue = 'blue';
  static const pink = 'pink';
  static const purple = 'purple';
}

Color inkColor(WsPalette ws, String color) => switch (color) {
  InkName.text => ws.text,
  InkName.data1 => ws.data1,
  InkName.data2 => ws.data2,
  InkName.data3 => ws.data3,
  InkName.yellow => WsPalette.light.tag4,
  InkName.green => WsPalette.light.tag5,
  InkName.blue => WsPalette.light.tag6,
  InkName.pink => WsPalette.light.tag8,
  InkName.purple => WsPalette.light.tag7,
  _ => Color(0xFF000000 | (int.tryParse(color.substring(1), radix: 16) ?? 0)),
};

const inkColors = [InkName.text, InkName.data1, InkName.data2, InkName.data3];

const noteColors = [
  InkName.yellow,
  InkName.pink,
  InkName.blue,
  InkName.green,
  InkName.purple,
];

Color noteColor(WsPalette ws, String color) => switch (color) {
  InkName.pink => ws.notePink,
  InkName.blue => ws.noteBlue,
  InkName.green => ws.noteGreen,
  InkName.purple => ws.notePurple,
  _ => ws.noteYellow,
};

const noteSizes = [16.0, 15.0, 14.0, 13.0, 12.0, 11.0, 10.0];

const notePadding = 12.0;

TextStyle boardTextStyle(double fontSize, Color color, bool hand) => TextStyle(
  fontSize: fontSize,
  height: 1.25,
  color: color,
  fontFamily: hand ? handFont : WsMetrics.fontUi.first,
  fontFamilyFallback: hand
      ? WsMetrics.fontUi
      : WsMetrics.fontUi.skip(1).toList(),
);

double noteFontSize(String text, double width, double height, bool hand) {
  final inner = Size(
    math.max(1, width - 2 * notePadding),
    math.max(0, height - 2 * notePadding),
  );
  for (final size in noteSizes) {
    final measure = TextPainter(
      text: TextSpan(
        text: text,
        style: boardTextStyle(size, const Color(0xFF000000), hand),
      ),
      textDirection: .ltr,
    )..layout(maxWidth: inner.width);
    final fits = measure.height <= inner.height;
    measure.dispose();
    if (fits) return size;
  }
  return noteSizes.last;
}

const highlightColors = [
  InkName.yellow,
  InkName.green,
  InkName.blue,
  InkName.pink,
];

bool isHexInk(String text) => RegExp(r'^#[0-9a-f]{6}$').hasMatch(text);

bool isHighlight(BridgeElement element) =>
    element.kind == .stroke && element.pen == .highlighter;

const highlighterSizes = [12.0, 18.0, 26.0];

double inkWidth(Pen pen, int width) =>
    (pen == .highlighter ? highlighterSizes : penSizes)[width.clamp(0, 2)];

StrokeOptions penOptions(Pen pen, int width, {bool complete = true}) =>
    StrokeOptions(
      size: inkWidth(pen, width),
      thinning: switch (pen) {
        .ball || .highlighter => 0,
        .fountain => 0.5,
        .brush => 0.8,
      },
      smoothing: 0.5,
      streamline: 0.5,
      simulatePressure: false,
      isComplete: complete,
    );

Path inkOutline(List<InkPoint> points, StrokeOptions options) {
  final outline = getStroke([
    for (final point in points) PointVector(point.x, point.y, point.pressure),
  ], options: options);
  final path = Path();
  if (outline.isEmpty) return path;
  path.moveTo(outline.first.dx, outline.first.dy);
  for (var at = 1; at < outline.length - 1; at++) {
    final mid = Offset.lerp(outline[at], outline[at + 1], 0.5)!;
    path.quadraticBezierTo(outline[at].dx, outline[at].dy, mid.dx, mid.dy);
  }
  path.close();
  return path;
}

const maxStrokePoints = 10000;

List<List<InkPoint>> splitInk(Iterable<InkPoint> ink) {
  final points = ink.toList();
  final pieces = <List<InkPoint>>[];
  for (var start = 0; start < points.length - 1 || pieces.isEmpty;) {
    final end = (start + maxStrokePoints).clamp(0, points.length);
    pieces.add(points.sublist(start, end));
    if (end >= points.length) break;
    start = end - 1;
  }
  return pieces;
}

Rect pointsBounds(List<InkPoint> points) {
  var (left, top, right, bottom) = (
    double.infinity,
    double.infinity,
    -double.infinity,
    -double.infinity,
  );
  for (final point in points) {
    left = math.min(left, point.x);
    top = math.min(top, point.y);
    right = math.max(right, point.x);
    bottom = math.max(bottom, point.y);
  }
  return .fromLTRB(left, top, right, bottom);
}

Rect frameOf(BridgeElement element) =>
    .fromLTWH(element.x, element.y, element.w, element.h);

Offset turned(BridgeElement element, Offset local) {
  if (element.rotation == 0) return local;
  final center = frameOf(element).center;
  final (sin, cos) = (math.sin(element.rotation), math.cos(element.rotation));
  final d = local - center;
  return center + Offset(d.dx * cos - d.dy * sin, d.dx * sin + d.dy * cos);
}

Offset unturned(BridgeElement element, Offset board) {
  if (element.rotation == 0) return board;
  final center = frameOf(element).center;
  final (sin, cos) = (math.sin(-element.rotation), math.cos(-element.rotation));
  final d = board - center;
  return center + Offset(d.dx * cos - d.dy * sin, d.dx * sin + d.dy * cos);
}

List<Offset> corners(BridgeElement element) {
  final frame = frameOf(element);
  return [
    turned(element, frame.topLeft),
    turned(element, frame.topRight),
    turned(element, frame.bottomRight),
    turned(element, frame.bottomLeft),
  ];
}

Rect boundsOf(BridgeElement element) {
  final points = corners(element);
  var bounds = Rect.fromPoints(points[0], points[2]);
  for (final point in points) {
    bounds = bounds.expandToInclude(
      Rect.fromCenter(center: point, width: 0, height: 0),
    );
  }
  return bounds.inflate(
    element.kind == .stroke
        ? inkWidth(element.pen, element.width)
        : penSizes.last,
  );
}

class BoardCache() {
  final _points = <String, List<InkPoint>>{};
  final _bounds = <String, Rect>{};

  final _outlines = <String, (Object, Path)>{};
  final _shapes = <String, (Object, Path)>{};
  final _notes = <String, ((String, double, double, bool), double)>{};

  @visibleForTesting
  int get entries => _outlines.length + _shapes.length;

  double noteSize(BridgeElement element, bool hand) {
    final key = (element.text, element.w, element.h, hand);
    final id = element.id;
    final held = id == null ? null : _notes[id];
    if (held case (final drawn, final size) when drawn == key) return size;
    final size = noteFontSize(element.text, element.w, element.h, hand);
    if (id != null) _notes[id] = (key, size);
    return size;
  }

  List<InkPoint> points(BridgeElement element) => switch (element.id) {
    final id? => _points.putIfAbsent(id, () => _decode(element.points)),
    null => _decode(element.points),
  };

  Rect bounds(BridgeElement element) => switch (element.id) {
    final id? => _bounds.putIfAbsent(id, () => pointsBounds(points(element))),
    null => pointsBounds(points(element)),
  };

  static List<InkPoint> _decode(Uint8List bytes) {
    try {
      return unpackPoints(bytes);
    } on FormatException {
      return const [];
    }
  }

  static Path _kept(
    Map<String, (Object, Path)> drawings,
    String? id,
    Object key,
    Path Function() draw,
  ) {
    if (id == null) return draw();
    if (drawings[id] case (final drawn, final path) when drawn == key) {
      return path;
    }
    final path = draw();
    drawings[id] = (key, path);
    return path;
  }

  Path outline(BridgeElement element) => _kept(_outlines, element.id, (
    element.pen,
    element.width,
  ), () => inkOutline(points(element), penOptions(element.pen, element.width)));

  Path shape(BridgeElement element, bool hand) => _kept(_shapes, element.id, (
    element.w,
    element.h,
    hand,
    element.width,
    element.shape,
    element.arrowhead,
  ), () => shapePath(element, hand));

  void renamed(Map<String, String> ids) {
    void rename<T>(Map<String, T> kept) {
      for (final MapEntry(key: from, value: to) in ids.entries) {
        if (kept.remove(from) case final value?) kept[to] = value;
      }
    }

    rename(_points);
    rename(_bounds);
    rename(_outlines);
    rename(_shapes);
    rename(_notes);
  }

  void keepOnly(Iterable<String> ids) {
    final kept = ids.toSet();
    _points.removeWhere((id, _) => !kept.contains(id));
    _bounds.removeWhere((id, _) => !kept.contains(id));
    _outlines.removeWhere((id, _) => !kept.contains(id));
    _shapes.removeWhere((id, _) => !kept.contains(id));
    _notes.removeWhere((id, _) => !kept.contains(id));
  }
}

bool isStored(BridgeElement element) =>
    element.id != null &&
    !element.id!.startsWith(pendingPrefix) &&
    !element.id!.startsWith(localPrefix);

const pendingPrefix = 'pending-';
const localPrefix = 'local-';

Path shapePath(BridgeElement element, bool hand) {
  final (w, h) = (element.w, element.h);
  final options = RoughOptions(seed: (element.seed - 1) % 0x7FFFFFFF + 1);
  switch (element.shape) {
    case .rectangle:
      final box = Rect.fromLTWH(0, 0, w, h);
      return hand
          ? roughPolygon([
              box.topLeft,
              box.topRight,
              box.bottomRight,
              box.bottomLeft,
            ], options)
          : (Path()..addRRect(.fromRectAndRadius(box, const .circular(4))));
    case .ellipse:
      final box = Rect.fromLTWH(0, 0, w, h);
      return hand ? roughEllipse(box, options) : ovalPath(box);
    case .triangle:
      final c = element.corners.length == 6
          ? element.corners
          : const [0.5, 0.0, 1.0, 1.0, 0.0, 1.0];
      final points = [
        for (var at = 0; at < 6; at += 2) Offset(c[at] * w, c[at + 1] * h),
      ];
      return hand
          ? roughPolygon(points, options)
          : (Path()..addPolygon(points, true));
    case .line:
      final (start, end) = (Offset.zero, Offset(w, h));
      final path = hand
          ? roughLine(start, end, options)
          : (Path()
              ..moveTo(0, 0)
              ..lineTo(w, h));
      if (element.arrowhead && (end - start).distance > 0) {
        final angle = (end - start).direction;
        final length = math.min(16.0, (end - start).distance / 3);
        Offset wing(double side) => end - .fromDirection(angle + side, length);
        final head = [wing(0.45), end, wing(-0.45)];
        path.addPath(
          hand
              ? roughPolyline(head, options)
              : (Path()..addPolygon(head, false)),
          .zero,
        );
      }
      return path;
  }
}

List<List<Offset>> shapeContours(BridgeElement element, bool hand) {
  final origin = Offset(element.x, element.y);
  return [
    for (final metric in shapePath(element, hand).computeMetrics())
      if (metric.length > 0)
        () {
          final steps = (metric.length / 2).ceil().clamp(1, 2000);
          return [
            for (var step = 0; step <= steps; step++)
              turned(
                element,
                origin +
                    metric
                        .getTangentForOffset(metric.length * step / steps)!
                        .position,
              ),
          ];
        }(),
  ];
}

List<Offset> samplesOf(BridgeElement element, BoardCache cache) {
  if (element.kind == .stroke) {
    final points = cache.points(element);
    final step = math.max(1, points.length ~/ 64);
    return [
      for (var at = 0; at < points.length; at += step)
        strokePoint(element, cache, points[at].offset),
    ];
  }
  final frame = frameOf(element);
  return [
    for (final point in [
      frame.topLeft,
      frame.topCenter,
      frame.topRight,
      frame.centerRight,
      frame.bottomRight,
      frame.bottomCenter,
      frame.bottomLeft,
      frame.centerLeft,
      frame.center,
    ])
      turned(element, point),
  ];
}

Offset strokePoint(BridgeElement element, BoardCache cache, Offset drawn) {
  final source = cache.bounds(element);
  final sx = source.width == 0 ? 1.0 : element.w / source.width;
  final sy = source.height == 0 ? 1.0 : element.h / source.height;
  return turned(
    element,
    Offset(
      element.x + (drawn.dx - source.left) * sx,
      element.y + (drawn.dy - source.top) * sy,
    ),
  );
}

bool touches(BridgeElement element, BoardCache cache, Offset at, double slop) {
  if (!boundsOf(element).inflate(slop).contains(at)) return false;
  switch (element.kind) {
    case .stroke:
      final points = cache.points(element);
      final half = inkWidth(element.pen, element.width) / 2 + slop;
      for (var i = 0; i < points.length; i++) {
        final a = strokePoint(element, cache, points[i].offset);
        final b = i + 1 < points.length
            ? strokePoint(element, cache, points[i + 1].offset)
            : a;
        if (distanceToSegment(at, a, b) <= half) return true;
      }
      return false;
    case .shape when element.shape == .line:
      final local = unturned(element, at);
      return distanceToSegment(
            local,
            Offset(element.x, element.y),
            Offset(element.x + element.w, element.y + element.h),
          ) <=
          slop + shapeWidths[element.width.clamp(0, 2)];
    case .shape || .text || .note || .image:
      return frameOf(element).inflate(slop).contains(unturned(element, at));
  }
}

List<BridgeElement> inkStrokes(
  List<InkPoint> ink, {
  required String color,
  required int width,
  required Pen pen,
}) => [
  for (final piece in splitInk(ink))
    newElement(
      .stroke,
      frame: pointsBounds(piece),
      color: color,
      width: width,
      pen: pen,
      points: packPoints(piece),
    ),
];

BridgeElement newElement(
  BridgeElementKind kind, {
  required Rect frame,
  required String color,
  required int width,
  Pen pen = .ball,
  Uint8List? points,
  BridgeShape shape = .rectangle,
  bool arrowhead = false,
  List<double> corners = const [],
  String text = '',
  double rotation = 0,
  int docPage = 0,
  BridgeBinding binding = const BridgeBinding(),
  BridgeMedia? media,
}) => BridgeElement(
  kind: kind,
  x: frame.left,
  y: frame.top,
  w: frame.width,
  h: frame.height,
  rotation: rotation,
  color: color,
  width: width,
  docPage: docPage,
  pen: pen,
  points: points ?? Uint8List(0),
  shape: shape,
  seed: math.Random().nextInt(1 << 31),
  arrowhead: arrowhead,
  corners: .fromList(corners),
  text: text,
  media: media,
  binding: binding,
);

BridgeElement copyElement(
  BridgeElement e, {
  String? id,
  double? x,
  double? y,
  double? w,
  double? h,
  double? rotation,
  String? color,
  int? width,
  int? docPage,
  bool? arrowhead,
  String? text,
  BridgeBinding? binding,
  String? replaces,
}) => BridgeElement(
  id: id,
  kind: e.kind,
  x: x ?? e.x,
  y: y ?? e.y,
  w: w ?? e.w,
  h: h ?? e.h,
  rotation: rotation ?? e.rotation,
  color: color ?? e.color,
  width: width ?? e.width,
  docPage: docPage ?? e.docPage,
  pen: e.pen,
  points: e.points,
  shape: e.shape,
  seed: e.seed,
  arrowhead: arrowhead ?? e.arrowhead,
  corners: e.corners,
  text: text ?? e.text,
  media: e.media,
  binding: binding ?? e.binding,
  replaces: replaces ?? e.replaces,
);

BridgeElementChange changeOf(
  BridgeElement element, {
  Rect? frame,
  double? rotation,
  String? color,
  int? width,
  String? text,
  bool? arrowhead,
  BridgeBinding? binding,
}) {
  final box = frame ?? frameOf(element);
  return BridgeElementChange(
    id: element.id!,
    x: box.left,
    y: box.top,
    w: box.width,
    h: box.height,
    rotation: rotation ?? element.rotation,
    color: color ?? element.color,
    width: width ?? element.width,
    text: text,
    arrowhead: arrowhead,
    binding: binding ?? element.binding,
  );
}
