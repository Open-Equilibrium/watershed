import 'package:flutter/painting.dart';

const _whole = 1 / 256;

bool fillSharp(Canvas canvas, Rect rect, Paint paint, {Rect? hole}) {
  final m = canvas.getTransform();
  if (paint.shader != null || paint.maskFilter != null) return false;
  if (paint.imageFilter != null || paint.colorFilter != null) return false;
  if (m[1] != 0 || m[4] != 0 || m[3] != 0 || m[7] != 0) return false;
  if (m[0] <= 0 || m[5] <= 0 || rect.isEmpty || !rect.isFinite) return false;
  Rect dots(Rect given) {
    final placed = Rect.fromLTRB(
      given.left * m[0] + m[12],
      given.top * m[5] + m[13],
      given.right * m[0] + m[12],
      given.bottom * m[5] + m[13],
    );
    double near(double edge) {
      final whole = edge.roundToDouble();
      return !paint.isAntiAlias
          ? (edge + 0.5).floorToDouble()
          : (edge - whole).abs() < _whole
          ? whole
          : edge;
    }

    return Rect.fromLTRB(
      near(placed.left),
      near(placed.top),
      near(placed.right),
      near(placed.bottom),
    );
  }

  final outer = dots(rect);
  final inner = hole == null || hole.isEmpty ? null : dots(hole);
  final across = _cuts([outer.left, outer.right, ?inner?.left, ?inner?.right]);
  final down = _cuts([outer.top, outer.bottom, ?inner?.top, ?inner?.bottom]);
  if (paint.isAntiAlias && inner == null && across.length + down.length == 4) {
    if (outer.width >= 1 && outer.height >= 1) return false;
  }
  final part = Paint()
    ..isAntiAlias = false
    ..blendMode = paint.blendMode;
  for (var y = 1; y < down.length; y++) {
    for (var x = 1; x < across.length; x++) {
      final cell = Rect.fromLTRB(
        across[x - 1],
        down[y - 1],
        across[x],
        down[y],
      );
      final share = _share(outer, cell) - _share(inner, cell);
      if (share <= 0) continue;
      part.color = paint.color.withValues(alpha: paint.color.a * share);
      canvas.drawRect(
        Rect.fromLTRB(
          (cell.left - m[12]) / m[0],
          (cell.top - m[13]) / m[5],
          (cell.right - m[12]) / m[0],
          (cell.bottom - m[13]) / m[5],
        ),
        part,
      );
    }
  }
  return true;
}

List<double> _cuts(List<double> edges) => {
  for (final edge in edges) ...[edge.floorToDouble(), edge.ceilToDouble()],
}.toList()..sort();

double _share(Rect? shape, Rect cell) {
  final both = shape?.intersect(cell);
  if (both == null || both.width <= 0 || both.height <= 0) return 0;
  return both.width * both.height / (cell.width * cell.height);
}

({Rect outer, Rect inner})? straightFrame(Path path, Paint paint) {
  if (paint.strokeJoin != StrokeJoin.miter) return null;
  final bounds = path.getBounds();
  final metrics = path.computeMetrics().iterator;
  if (!metrics.moveNext() || !metrics.current.isClosed) return null;
  final length = metrics.current.length;
  final around = 2 * (bounds.width + bounds.height);
  if ((length - around).abs() > around * 1e-4 || metrics.moveNext()) {
    return null;
  }
  final half = paint.strokeWidth / 2;
  return (outer: bounds.inflate(half), inner: bounds.deflate(half));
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
