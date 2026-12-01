import 'dart:math' as math;
import 'dart:ui';

import '../rust/api/workspace.dart';

const gridColumns = 12;
const arrangedWidth = 1120.0;
const narrowWidth = 760.0;
const tileGap = 16.0;

class TileSpec {
  TileSpec(this.lead, this.first);

  final BridgeView lead;

  final int first;

  bool get section => lead.kind == BridgeBlockKind.section;

  int get column => lead.tile?.column ?? 0;

  int get span => lead.tile?.span ?? gridColumns;

  int? get rows => lead.tile?.rows;
}

List<TileSpec> tilesOf(List<BridgeView> views) => [
  for (final (index, view) in views.indexed) TileSpec(view, index),
];

bool arranged(List<TileSpec> tiles) =>
    tiles.any((tile) => tile.span < gridColumns || tile.column > 0);

List<Rect> place(
  List<TileSpec> tiles, {
  required double width,
  required double Function(TileSpec tile) heightOf,
  double gap = tileGap,
  bool narrow = false,
  int columns = gridColumns,
}) {
  final step = (width + gap) / columns;
  final tops = List<double>.filled(columns, 0);
  final placed = <Rect>[];
  for (final tile in tiles) {
    var (column, span) = (
      math.min(tile.column, columns - 1),
      math.min(tile.span, columns),
    );
    column = math.min(column, columns - span);
    if (narrow) {
      final half = columns ~/ 2;
      if (span < half) {
        span = half;
        column = column < half ? 0 : half;
      } else {
        (column, span) = (0, columns);
      }
    }
    final top = tops.sublist(column, column + span).reduce(math.max);
    final height = heightOf(tile);
    placed.add(Rect.fromLTWH(column * step, top, span * step - gap, height));
    for (var at = column; at < column + span; at++) {
      tops[at] = top + height + gap;
    }
  }
  return placed;
}

Rect? ruleBeside(Rect rect, List<Rect> rects) =>
    rects.any(
      (other) =>
          (rect.left - other.right - tileGap).abs() < 0.5 &&
          other.top < rect.bottom &&
          rect.top < other.bottom,
    )
    ? Rect.fromLTWH(rect.left - tileGap / 2, rect.top, 1, rect.height)
    : null;
