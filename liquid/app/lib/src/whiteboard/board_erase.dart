part of 'board_surface.dart';

extension _BoardErase on BoardSurfaceState {
  double get _eraserRadius =>
      const [6.0, 12.0, 24.0][tools.widthOf(BoardTool.eraser).clamp(0, 2)] /
      board.zoom;

  bool _sweep(Offset at) {
    final radius = _eraserRadius;
    final kept = <BridgeElement>[];
    var changed = false;
    for (final element in board.elements) {
      if (element.id?.startsWith(pendingPrefix) ?? false) {
        kept.add(element);
        continue;
      }
      if ((tools.highlighterOnly && !isHighlight(element)) ||
          !touches(element, board.cache, at, radius)) {
        kept.add(element);
        continue;
      }
      final partial =
          !tools.wholeEraser &&
          (element.kind == BridgeElementKind.stroke ||
              element.kind == BridgeElementKind.shape);
      final ink = partial ? _inked(element, at, radius) : element;
      if (ink == null) {
        kept.add(element);
        continue;
      }
      changed = true;
      if (!partial) {
        _taken(element);
        continue;
      }
      final source = board.cache.bounds(ink);
      final sx = source.width == 0 ? 1.0 : ink.w / source.width;
      final sy = source.height == 0 ? 1.0 : ink.h / source.height;
      InkPoint toBoard(InkPoint point) => InkPoint(
        ink.x + (point.x - source.left) * sx,
        ink.y + (point.y - source.top) * sy,
        point.pressure,
      );
      InkPoint toSource(InkPoint point) => InkPoint(
        source.left + (point.x - ink.x) / sx,
        source.top + (point.y - ink.y) / sy,
        point.pressure,
      );
      final pieces = eraseInside(
        [for (final point in board.cache.points(ink)) toBoard(point)],
        unturned(ink, at),
        radius,
        halfWidth:
            inkWidth(ink.pen, ink.width) / 2 * math.max(sx.abs(), sy.abs()),
      );
      _taken(element);
      for (final boardPiece in pieces) {
        final piece = [for (final point in boardPiece) toSource(point)];
        final bounds = pointsBounds(piece);
        final unturnedFrame = Rect.fromLTWH(
          ink.x + (bounds.left - source.left) * sx,
          ink.y + (bounds.top - source.top) * sy,
          bounds.width * sx,
          bounds.height * sy,
        );
        final made = newElement(
          BridgeElementKind.stroke,
          frame: Rect.fromCenter(
            center: turned(ink, unturnedFrame.center),
            width: unturnedFrame.width,
            height: unturnedFrame.height,
          ),
          rotation: ink.rotation,
          color: ink.color,
          width: ink.width,
          docPage: ink.docPage,
          pen: ink.pen,
          points: packPoints(piece),
        );
        final local = copyElement(
          made,
          id: '$localPrefix${_localIds++}',
          arrowhead: false,
          text: '',
          replaces: (element.id?.startsWith(localPrefix) ?? false)
              ? element.replaces
              : element.id,
        );
        kept.add(local);
        _pieces.putIfAbsent('', () => []).add(local);
      }
    }
    if (changed) board.elements = kept;
    return changed;
  }

  BridgeElement? _inked(BridgeElement element, Offset at, double radius) {
    if (element.kind == BridgeElementKind.stroke) return element;
    final origin = Offset(element.x, element.y);
    final points = <InkPoint>[];
    for (final metric in shapePath(element, board.handDrawn).computeMetrics()) {
      if (metric.length == 0) continue;
      final steps = (metric.length / 2).ceil().clamp(1, 2000);
      for (var step = 0; step <= steps; step++) {
        final local = metric
            .getTangentForOffset(metric.length * step / steps)!
            .position;
        final point = turned(element, origin + local);
        points.add(InkPoint(point.dx, point.dy));
      }
    }
    if (points.isEmpty) return null;
    final ink = newElement(
      BridgeElementKind.stroke,
      frame: pointsBounds(points),
      color: element.color,
      width: element.width,
      docPage: element.docPage,
      points: packPoints(points),
    );
    return touches(ink, board.cache, at, radius) ? ink : null;
  }

  void _taken(BridgeElement element) {
    final id = element.id;
    if (id == null || id.startsWith(pendingPrefix)) return;
    if (id.startsWith(localPrefix)) {
      _pieces['']?.removeWhere((piece) => piece.id == id);
    } else {
      _erased.add(id);
    }
  }

  void _endErase() {
    final pieces = [
      for (final piece in _pieces[''] ?? const <BridgeElement>[])
        copyElement(piece, arrowhead: false, text: ''),
    ];
    final removed = [..._erased];
    _erased.clear();
    _pieces.clear();
    board.elements = [
      for (final element in board.elements)
        if (!(element.id?.startsWith(localPrefix) ?? false)) element,
    ];
    unawaited(board.edit(add: pieces, remove: removed));
  }
}
