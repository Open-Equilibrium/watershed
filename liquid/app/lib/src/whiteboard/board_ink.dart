part of 'board_surface.dart';

extension _BoardInk on BoardSurfaceState {
  void _startInk(Offset at, PointerDownEvent event) {
    _drag = _Drag.ink;
    _snapped = null;
    _ink
      ..clear()
      ..add(InkPoint(at.dx, at.dy, _pressure(event)));
    _armHold();
    _showInk();
  }

  BoardTool get _inkTool => switch (tools.tool) {
    .shape || .highlighter => tools.tool,
    _ => .pen,
  };
  String get _inkColor => tools.colorOf(_inkTool);
  int get _inkWidth => tools.widthOf(_inkTool);
  BridgePen get _inkPen => switch (tools.tool) {
    .shape => .ball,
    .highlighter => .highlighter,
    _ => tools.pen,
  };

  void _endInk() {
    final snapping = tools.tool == .shape;
    if (board.paged && _ink.isNotEmpty) {
      final page = board.pageAt(_ink.first.offset);
      final sheet = page == null ? null : board.sheets[page];
      final inside = sheet == null
          ? 0
          : _ink.takeWhile((point) => sheet.contains(point.offset)).length;
      _ink.removeRange(inside, _ink.length);
    }
    if (tools.tool == .highlighter && _ink.length > 2) {
      final (first, last) = (_ink.first, _ink.last);
      var length = 0.0;
      for (var at = 1; at < _ink.length; at++) {
        length += (_ink[at].offset - _ink[at - 1].offset).distance;
      }
      if ((last.offset - first.offset).distance >= 0.9 * length) {
        _ink
          ..clear()
          ..addAll([first, last]);
      }
    }
    final shape = _snapped ?? (snapping ? _shapeOf(_ink) : null);
    if (shape != null) {
      unawaited(board.edit(add: [shape]));
    } else if (_ink.isNotEmpty) {
      if (tools.tool == .pen && closedLoop(_ink)) {
        _holdLoop(.of(_ink));
      } else {
        unawaited(board.edit(add: _strokesOf(_ink)));
      }
    }
    _ink.clear();
    _snapped = null;
  }

  List<BridgeElement> _strokesOf(List<InkPoint> ink) =>
      inkStrokes(ink, color: _inkColor, width: _inkWidth, pen: _inkPen);

  BridgeElement? _shapeOf(List<InkPoint> ink) {
    final snapped = snapShape([for (final point in ink) point.offset]);
    if (snapped == null) return null;
    final color = _inkColor;
    final width = _inkWidth;
    switch (snapped.kind) {
      case .line:
        final [a, b] = snapped.points;
        return newElement(
          .shape,
          frame: .fromLTWH(a.dx, a.dy, b.dx - a.dx, b.dy - a.dy),
          color: color,
          width: width,
          shape: .line,
        );
      case .rectangle || .ellipse:
        return newElement(
          .shape,
          frame: .fromCenter(
            center: snapped.center,
            width: snapped.width,
            height: snapped.height,
          ),
          rotation: snapped.rotation,
          color: color,
          width: width,
          shape: snapped.kind == .rectangle ? .rectangle : .ellipse,
        );
      case .triangle:
        final box = Rect.fromPoints(snapped.points[0], snapped.points[1])
            .expandToInclude(
              Rect.fromCenter(center: snapped.points[2], width: 0, height: 0),
            );
        if (box.width == 0 || box.height == 0) return null;
        return newElement(
          .shape,
          frame: box,
          color: color,
          width: width,
          shape: .triangle,
          corners: [
            for (final corner in snapped.points) ...[
              (corner.dx - box.left) / box.width,
              (corner.dy - box.top) / box.height,
            ],
          ],
        );
    }
  }

  BridgeElement _dragShape(Offset from, Offset to) {
    final shift = HardwareKeyboard.instance.isShiftPressed;
    final kind = tools.shape;
    var end = to;
    final line = kind == .line || kind == .arrow;
    if (shift && line) {
      final d = to - from;
      final step = math.pi / 12;
      final angle = (d.direction / step).round() * step;
      end = from + .fromDirection(angle, d.distance);
    } else if (shift) {
      final d = to - from;
      final side = math.max(d.dx.abs(), d.dy.abs());
      end = from + Offset(side * d.dx.sign, side * d.dy.sign);
    }
    final bound = kind == .arrow
        ? bindArrow(board.elements, from, end, 12 / board.zoom)
        : (binding: const BridgeBinding(), from: from, to: end);
    final frame = line
        ? Rect.fromLTWH(
            bound.from.dx,
            bound.from.dy,
            bound.to.dx - bound.from.dx,
            bound.to.dy - bound.from.dy,
          )
        : Rect.fromPoints(from, end);
    return newElement(
      .shape,
      frame: frame,
      color: tools.colorOf(.shape),
      width: tools.widthOf(.shape),
      shape: switch (kind) {
        .ellipse => .ellipse,
        .line || .arrow => .line,
        _ => .rectangle,
      },
      arrowhead: kind == .arrow,
      binding: bound.binding,
    );
  }
}
