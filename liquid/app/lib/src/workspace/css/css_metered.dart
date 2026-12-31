import 'dart:io';
import 'dart:math' as math;
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';

import 'css_border.dart' show roundPath;
import 'css_limits.dart';

final class const Spent() implements Exception;

final class Work([final void Function()? _ended]) {
  var left = maxWork;
  var _ahead = maxWork;

  static final _weights = Expando<int>();

  static void weigh(Object thing, int weight) => _weights[thing] = weight;

  static int of(Object thing) => _weights[thing] ?? 0;

  void renew() => left = _ahead = maxWork;

  void spend([int cost = 1]) {
    if (cost > left) {
      _ended?.call();
      throw const Spent();
    }
    left -= cost;
  }

  ui.Picture record(void Function(MeteredCanvas canvas) draw) => ahead(() {
    final recording = Recording(this);
    recording.canvas.bounded(() => draw(recording.canvas));
    return recording.end();
  });

  T ahead<T>(T Function() draw) {
    final before = left;
    final most = left = math.min(left, _ahead);
    try {
      return draw();
    } finally {
      _ahead = math.max(0, _ahead - (most - left));
      left = before;
    }
  }
}

final class Recording(final Work _work) {
  final _recorder = ui.PictureRecorder();
  late final _before = _work.left;
  late final canvas = MeteredCanvas(Canvas(_recorder), _work);

  this {
    _before;
  }

  ui.Picture end() {
    canvas.unwind();
    final picture = _recorder.endRecording();
    Work.weigh(picture, _before - _work.left);
    return picture;
  }
}

final class MeteredContext(final PaintingContext _outer, final Work _work)
    extends PaintingContext {
  this : super(ContainerLayer(), _outer.estimatedBounds);

  Canvas? _raw;
  late MeteredCanvas _canvas;

  @override
  MeteredCanvas get canvas {
    final raw = _outer.canvas;
    if (!identical(raw, _raw)) _canvas = MeteredCanvas(_raw = raw, _work);
    return _canvas;
  }

  void bounded(void Function() paint) {
    try {
      paint();
    } on Spent {
      canvas.unwind();
    }
  }

  @override
  void pushLayer(
    ContainerLayer childLayer,
    PaintingContextCallback painter,
    Offset offset, {
    Rect? childPaintBounds,
  }) => _outer.pushLayer(
    childLayer,
    (context, offset) {
      final inner = MeteredContext(context, _work);
      inner.bounded(() => painter(inner, offset));
    },
    offset,
    childPaintBounds: childPaintBounds,
  );

  @override
  void paintChild(RenderObject child, Offset offset) =>
      _outer.paintChild(child, offset);

  @override
  void addLayer(Layer layer) => _outer.addLayer(layer);

  @override
  void stopRecordingIfNeeded() {
    super.stopRecordingIfNeeded();
    _outer.stopRecordingIfNeeded();
  }

  @override
  void setIsComplexHint() => _outer.setIsComplexHint();

  @override
  void setWillChangeHint() => _outer.setWillChangeHint();
}

const _largeRadius = 128.0;
bool _large(double diameter) => Platform.isLinux && diameter > 2 * _largeRadius;

Path ovalPath(Rect oval) {
  if (!_large(oval.longestSide)) return Path()..addOval(oval);
  return Path()
    ..arcTo(oval, 0, math.pi, true)
    ..arcTo(oval, math.pi, math.pi, false)
    ..close();
}

final class MeteredCanvas(var Canvas _inner, final Work _work)
    implements Canvas {
  Matrix4? _under;
  var _saved = <({int left, int times})>[];

  void bounded(void Function() draw) {
    final depth = _saved.length;
    try {
      draw();
    } on Spent {
      unwind(depth);
    }
  }

  void unwind([int depth = 0]) {
    while (_saved.length > depth) {
      restore();
    }
  }

  ui.Picture kept(void Function() draw) {
    final (inner, under, saved) = (_inner, _under, _saved);
    _under = .fromFloat64List(getTransform());
    try {
      return _work.record((canvas) {
        _inner = canvas._inner;
        _saved = [];
        bounded(draw);
      });
    } finally {
      _inner = inner;
      _under = under;
      _saved = saved;
    }
  }

  static int _filled(Rect rect) {
    final area = rect.width.abs() * rect.height.abs();
    return area < maxFillWork * workPixels ? area ~/ workPixels : maxFillWork;
  }

  @override
  void save() {
    _work.spend();
    _saved.add((left: 0, times: 0));
    _inner.save();
  }

  @override
  void saveLayer(Rect? bounds, Paint paint) {
    final times = paint.imageFilter == null ? 1 : 3;
    _work.spend(20 * times);
    _saved.add((left: _work.left, times: times));
    _inner.saveLayer(bounds, paint);
  }

  @override
  void restore() {
    if (_saved.isEmpty) return;
    final (:left, :times) = _saved.removeLast();
    if (times > 0) {
      _work.left -= times * math.min(maxFillWork, left - _work.left);
    }
    _inner.restore();
  }

  @override
  void restoreToCount(int count) {
    while (_saved.isNotEmpty && getSaveCount() > count) {
      restore();
    }
  }

  @override
  int getSaveCount() => _inner.getSaveCount();

  @override
  void translate(double dx, double dy) => _inner.translate(dx, dy);

  @override
  void scale(double sx, [double? sy]) => _inner.scale(sx, sy);

  @override
  void rotate(double radians) => _inner.rotate(radians);

  @override
  void skew(double sx, double sy) => _inner.skew(sx, sy);

  @override
  void transform(Float64List matrix4) => _inner.transform(matrix4);

  @override
  Float64List getTransform() {
    final own = _inner.getTransform();
    final under = _under;
    if (under == null) return own;
    return under.multiplied(.fromFloat64List(own)).storage;
  }

  @override
  void clipRect(
    Rect rect, {
    ui.ClipOp clipOp = .intersect,
    bool doAntiAlias = true,
  }) {
    _work.spend();
    _inner.clipRect(rect, clipOp: clipOp, doAntiAlias: doAntiAlias);
  }

  @override
  void clipRRect(RRect rrect, {bool doAntiAlias = true}) {
    _work.spend();
    _inner.clipRRect(rrect, doAntiAlias: doAntiAlias);
  }

  @override
  void clipRSuperellipse(
    ui.RSuperellipse rsuperellipse, {
    bool doAntiAlias = true,
  }) {
    _work.spend();
    _inner.clipRSuperellipse(rsuperellipse, doAntiAlias: doAntiAlias);
  }

  @override
  void clipPath(Path path, {bool doAntiAlias = true}) {
    _work.spend(8 + Work.of(path));
    _inner.clipPath(path, doAntiAlias: doAntiAlias);
  }

  @override
  Rect getLocalClipBounds() => _inner.getLocalClipBounds();

  @override
  Rect getDestinationClipBounds() => _inner.getDestinationClipBounds();

  @override
  void drawColor(Color color, BlendMode blendMode) {
    _work.spend(1 + maxFillWork);
    _inner.drawColor(color, blendMode);
  }

  @override
  void drawLine(Offset p1, Offset p2, Paint paint) {
    _work.spend();
    _inner.drawLine(p1, p2, paint);
  }

  @override
  void drawPaint(Paint paint) {
    _work.spend(1 + maxFillWork);
    _inner.drawPaint(paint);
  }

  @override
  void drawRect(Rect rect, Paint paint) {
    _work.spend(1 + _filled(rect));
    _inner.drawRect(rect, paint);
  }

  static bool _largeCorners(RRect box) =>
      Platform.isLinux &&
      (box.tlRadiusX > _largeRadius ||
          box.trRadiusX > _largeRadius ||
          box.blRadiusX > _largeRadius ||
          box.brRadiusX > _largeRadius);

  @override
  void drawRRect(RRect rrect, Paint paint) {
    if (_largeCorners(rrect)) {
      return drawPath(roundPath(rrect.scaleRadii()), paint);
    }
    _work.spend(1 + _filled(rrect.outerRect));
    _inner.drawRRect(rrect, paint);
  }

  @override
  void drawDRRect(RRect outer, RRect inner, Paint paint) {
    if (_largeCorners(outer)) {
      final path = roundPath(outer.scaleRadii())..fillType = .evenOdd;
      if (!inner.isEmpty) path.addPath(roundPath(inner.scaleRadii()), .zero);
      return drawPath(path, paint);
    }
    _work.spend(1 + _filled(outer.outerRect));
    _inner.drawDRRect(outer, inner, paint);
  }

  @override
  void drawRSuperellipse(ui.RSuperellipse rsuperellipse, Paint paint) {
    _work.spend(1 + _filled(rsuperellipse.outerRect));
    _inner.drawRSuperellipse(rsuperellipse, paint);
  }

  @override
  void drawOval(Rect rect, Paint paint) {
    if (_large(rect.longestSide)) return drawPath(ovalPath(rect), paint);
    _work.spend(1 + _filled(rect));
    _inner.drawOval(rect, paint);
  }

  @override
  void drawCircle(Offset c, double radius, Paint paint) {
    final rect = Rect.fromCircle(center: c, radius: radius);
    if (_large(2 * radius)) return drawPath(ovalPath(rect), paint);
    _work.spend(1 + _filled(rect));
    _inner.drawCircle(c, radius, paint);
  }

  @override
  void drawArc(
    Rect rect,
    double startAngle,
    double sweepAngle,
    bool useCenter,
    Paint paint,
  ) {
    _work.spend(1 + _filled(rect));
    _inner.drawArc(rect, startAngle, sweepAngle, useCenter, paint);
  }

  @override
  void drawPath(Path path, Paint paint) {
    _work.spend(2 + Work.of(path) + _filled(path.getBounds()));
    _inner.drawPath(path, paint);
  }

  @override
  void drawImage(ui.Image image, Offset offset, Paint paint) {
    _work.spend(
      2 + _filled(offset & Size(image.width + 0.0, image.height + 0.0)),
    );
    _inner.drawImage(image, offset, paint);
  }

  @override
  void drawImageRect(ui.Image image, Rect src, Rect dst, Paint paint) {
    _work.spend(2 + _filled(dst));
    _inner.drawImageRect(image, src, dst, paint);
  }

  @override
  void drawImageNine(ui.Image image, Rect center, Rect dst, Paint paint) {
    _work.spend(9 + _filled(dst));
    _inner.drawImageNine(image, center, dst, paint);
  }

  @override
  void drawPicture(ui.Picture picture) {
    _work.spend(math.max(1, Work.of(picture)));
    _inner.drawPicture(picture);
  }

  @override
  void drawParagraph(ui.Paragraph paragraph, Offset offset) {
    _work.spend(2 + Work.of(paragraph));
    _inner.drawParagraph(paragraph, offset);
  }

  @override
  void drawPoints(ui.PointMode pointMode, List<Offset> points, Paint paint) {
    _work.spend(1 + points.length);
    _inner.drawPoints(pointMode, points, paint);
  }

  @override
  void drawRawPoints(ui.PointMode pointMode, Float32List points, Paint paint) {
    _work.spend(1 + points.length);
    _inner.drawRawPoints(pointMode, points, paint);
  }

  @override
  void drawVertices(ui.Vertices vertices, BlendMode blendMode, Paint paint) {
    _work.spend(4);
    _inner.drawVertices(vertices, blendMode, paint);
  }

  @override
  void drawAtlas(
    ui.Image atlas,
    List<RSTransform> transforms,
    List<Rect> rects,
    List<Color>? colors,
    BlendMode? blendMode,
    Rect? cullRect,
    Paint paint,
  ) {
    _work.spend(2 + rects.length);
    _inner.drawAtlas(
      atlas,
      transforms,
      rects,
      colors,
      blendMode,
      cullRect,
      paint,
    );
  }

  @override
  void drawRawAtlas(
    ui.Image atlas,
    Float32List rstTransforms,
    Float32List rects,
    Int32List? colors,
    BlendMode? blendMode,
    Rect? cullRect,
    Paint paint,
  ) {
    _work.spend(2 + rects.length);
    _inner.drawRawAtlas(
      atlas,
      rstTransforms,
      rects,
      colors,
      blendMode,
      cullRect,
      paint,
    );
  }

  @override
  void drawShadow(
    Path path,
    Color color,
    double elevation,
    bool transparentOccluder,
  ) {
    _work.spend(20 + Work.of(path));
    _inner.drawShadow(path, color, elevation, transparentOccluder);
  }
}
