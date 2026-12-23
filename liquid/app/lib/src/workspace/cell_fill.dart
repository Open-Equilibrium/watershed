import 'dart:async';

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';

import '../rust/api/cells.dart';
import '../theme/theme.dart';
import 'reread.dart';
import 'table_range.dart';

class CellFill({
  required final Future<BridgeFill> Function(CellRange from, int rows) read,
  required final Future<List<List<BridgeFilledCell?>>> Function(
    BridgeFill fill,
    int start,
    int limit,
  )
  shown,
  required final String Function(int field, BridgeFilledCell cell) text,
  required final void Function(CellRange from, int rows, BridgeFill? seen)
  write,
}) extends ChangeNotifier {
  CellRange? from;
  int rows = 0;
  Offset? pointer;
  (int, int) _lines = (0, 0);

  Map<CellPlace, String> _cells = const {};
  String? last;

  (int, BridgeFill)? _seen;

  late final _read = Reread(_readShown);

  bool _disposed = false;

  bool get dragging => from != null;

  String? at(int row, int field) => _cells[(row, field)];

  bool covers(int row, int field) => switch (from) {
    final from? when field >= from.left && field <= from.right =>
      rows > 0
          ? row > from.bottom && row <= from.bottom + rows
          : row < from.top && row >= from.top + rows,
    _ => false,
  };

  void start(CellRange range) {
    from = range;
    rows = 0;
    _seen = null;
    notifyListeners();
  }

  void to(int row, Offset pointer, (int, int) lines) {
    final from = this.from;
    if (from == null) return;
    this.pointer = pointer;
    _lines = lines;
    rows = row > from.bottom
        ? row - from.bottom
        : row < from.top
        ? row - from.top
        : 0;
    if (rows == 0) {
      _cells = const {};
      last = null;
    } else {
      unawaited(_read());
    }
    notifyListeners();
  }

  void drop() {
    final (from, rows, seen) = (this.from, this.rows, _seen);
    cancel();
    if (from == null || rows == 0) return;
    write(from, rows, seen?.$1 == rows ? seen!.$2 : null);
  }

  void cancel() {
    if (from == null) return;
    from = null;
    pointer = null;
    rows = 0;
    _cells = const {};
    last = null;
    if (!_disposed) notifyListeners();
  }

  Future<void> _readShown() async {
    final (from, rows) = (this.from, this.rows);
    if (from == null || rows == 0) return;
    try {
      await _show(from, rows);
    } on Object catch (_) {
      _cells = const {};
      last = null;
    }
  }

  Future<void> _show(CellRange from, int rows) async {
    final fill = await read(from, rows);
    final count = fill.onto.length + fill.added;
    if (count == 0) return;
    int row(int step) =>
        rows > 0 ? from.bottom + 1 + step : from.top - 1 - step;
    final (top, bottom) = _lines;
    final start = (rows > 0 ? top - from.bottom - 1 : from.top - 1 - bottom)
        .clamp(0, count - 1);
    final limit = (bottom - top + 1).clamp(1, count - start);
    final cells = await shown(fill, start, limit);
    final ends = start + limit == count
        ? cells
        : await shown(fill, count - 1, 1);
    if (_disposed || this.from != from) return;
    _seen = (rows, fill);
    _cells = {
      for (final (step, line) in cells.indexed)
        for (final (at, cell) in line.indexed)
          if (cell != null)
            (row(start + step), from.left + at): text(from.left + at, cell),
    };
    last = [
      for (final (at, cell)
          in (ends.lastOrNull ?? const <BridgeFilledCell?>[]).indexed)
        if (cell != null) text(from.left + at, cell),
    ].where((text) => text.isNotEmpty).join(' · ');
    notifyListeners();
  }

  @override
  void dispose() {
    _disposed = true;
    super.dispose();
  }
}

class CellDrag({
  required final bool Function(Offset at) begins,
  final bool eager = false,
  super.supportedDevices,
}) extends PanGestureRecognizer {
  @override
  bool isPointerAllowed(PointerEvent event) =>
      super.isPointerAllowed(event) && begins(event.position);

  @override
  void addAllowedPointer(PointerDownEvent event) {
    super.addAllowedPointer(event);
    if (eager && event.kind == .touch) resolve(.accepted);
  }
}

typedef DragPart = ({
  ValueChanged<Offset> start,
  ValueChanged<Offset> move,
  VoidCallback end,
  VoidCallback cancel,
});

class const CellDragArea({
  super.key,
  required final DragPart drag,
  required final Widget child,
  final bool Function(Offset at) begins = _anywhere,
  final VoidCallback? onDoubleTap,
  final bool touch = false,
}) extends StatelessWidget {
  static bool _anywhere(Offset _) => true;

  static const _precise = {
    PointerDeviceKind.mouse,
    PointerDeviceKind.stylus,
    PointerDeviceKind.invertedStylus,
  };

  @override
  Widget build(BuildContext context) => RawGestureDetector(
    excludeFromSemantics: true,
    gestures: {
      CellDrag: GestureRecognizerFactoryWithHandlers<CellDrag>(
        () => CellDrag(
          begins: begins,
          eager: touch,
          supportedDevices: touch ? null : _precise,
        ),
        (recognizer) => recognizer
          ..dragStartBehavior = .down
          ..onStart = ((details) => drag.start(details.globalPosition))
          ..onUpdate = ((details) => drag.move(details.globalPosition))
          ..onEnd = ((_) => drag.end())
          ..onCancel = drag.cancel,
      ),
      if (onDoubleTap != null)
        DoubleTapGestureRecognizer:
            GestureRecognizerFactoryWithHandlers<DoubleTapGestureRecognizer>(
              DoubleTapGestureRecognizer.new,
              (recognizer) => recognizer.onDoubleTap = onDoubleTap,
            ),
    },
    child: child,
  );
}

class const RangeHandle({
  super.key,
  required final DragPart drag,
  final VoidCallback? onDoubleTap,
  final bool round = false,
}) extends StatelessWidget {
  static const size = 7.0;
  static const roundSize = 13.0;
  static const around = 4.0;

  static double reach({required bool round}) =>
      (round ? roundSize : size) / 2 + around;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final side = round ? roundSize : size;
    return MouseRegion(
      cursor: SystemMouseCursors.precise,
      child: CellDragArea(
        drag: drag,
        onDoubleTap: onDoubleTap,
        touch: true,
        child: ColoredBox(
          color: const Color(0x00000000),
          child: Padding(
            padding: const .all(around),
            child: Container(
              width: side,
              height: side,
              decoration: BoxDecoration(
                color: ws.accent,
                border: .all(color: ws.card),
                shape: round ? .circle : .rectangle,
              ),
            ),
          ),
        ),
      ),
    );
  }
}
