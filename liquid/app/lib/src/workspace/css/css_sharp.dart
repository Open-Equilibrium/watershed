import 'package:flutter/painting.dart';

typedef _Span = ({double from, double to, double cover});

bool fillSharp(Canvas canvas, Rect rect, Paint paint) {
  final m = canvas.getTransform();
  if (paint.shader != null || paint.maskFilter != null) return false;
  if (paint.imageFilter != null || paint.colorFilter != null) return false;
  if (m[1] != 0 || m[4] != 0 || m[3] != 0 || m[7] != 0) return false;
  if (m[0] <= 0 || m[5] <= 0 || !paint.isAntiAlias) return false;
  if (rect.isEmpty || !rect.isFinite) return false;
  final across = _spans(rect.left * m[0] + m[12], rect.right * m[0] + m[12]);
  final down = _spans(rect.top * m[5] + m[13], rect.bottom * m[5] + m[13]);
  if (across.length + down.length == 2 &&
      across.first.cover == 1 &&
      down.first.cover == 1) {
    return false;
  }
  final colour = paint.color;
  final part = Paint()
    ..isAntiAlias = false
    ..blendMode = paint.blendMode;
  for (final y in down) {
    for (final x in across) {
      part.color = colour.withValues(alpha: colour.a * x.cover * y.cover);
      canvas.drawRect(
        Rect.fromLTRB(
          (x.from - m[12]) / m[0],
          (y.from - m[13]) / m[5],
          (x.to - m[12]) / m[0],
          (y.to - m[13]) / m[5],
        ),
        part,
      );
    }
  }
  return true;
}

const _whole = 1 / 256;

List<_Span> _spans(double from, double to) {
  final (first, last) = (
    (from + _whole).floorToDouble(),
    (to - _whole).ceilToDouble(),
  );
  if (last - first <= 1) {
    return [(from: first, to: first + 1, cover: to - from)];
  }
  final (inner, outer) = (
    from - first > _whole ? first + 1 : first,
    last - to > _whole ? last - 1 : last,
  );
  return [
    if (inner > first) (from: first, to: inner, cover: inner - from),
    if (outer > inner) (from: inner, to: outer, cover: 1),
    if (last > outer) (from: outer, to: last, cover: to - outer),
  ];
}

Rect? straightLine(Path path, Paint paint) {
  final bounds = path.getBounds();
  final half = paint.strokeWidth / 2;
  final flat = bounds.height == 0 && bounds.width > 0;
  if (!flat && !(bounds.width == 0 && bounds.height > 0)) return null;
  if (paint.strokeCap == StrokeCap.round) return null;
  final metrics = path.computeMetrics().iterator;
  if (!metrics.moveNext()) return null;
  final length = metrics.current.length;
  if ((length - bounds.longestSide).abs() > 1e-3 || metrics.moveNext()) {
    return null;
  }
  final more = paint.strokeCap == StrokeCap.square ? half : 0.0;
  return Rect.fromLTRB(
    bounds.left - (flat ? more : half),
    bounds.top - (flat ? half : more),
    bounds.right + (flat ? more : half),
    bounds.bottom + (flat ? half : more),
  );
}
