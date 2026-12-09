import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../browser/browser_viewport.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

const deviceHandleRail = 10.0;
const _reach = 4.0;
const _gripFade = Duration(milliseconds: 150);
const _stepSettle = Duration(milliseconds: 150);

typedef DeviceRoom = ({double left, double right, double bottom});

const _noRoom = (left: 0.0, right: 0.0, bottom: 0.0);

class DeviceScroll extends ChangeNotifier {
  DeviceScroll() {
    vertical.addListener(notifyListeners);
    horizontal.addListener(notifyListeners);
  }

  final vertical = ScrollController();
  final horizontal = ScrollController();
  DeviceViewport? _roomOf;
  DeviceRoom _room = _noRoom;

  Offset get offset => Offset(
    horizontal.hasClients ? horizontal.offset : 0.0,
    vertical.hasClients ? vertical.offset : 0.0,
  );

  DeviceRoom roomFor(DeviceViewport? viewport) =>
      viewport != null && viewport == _roomOf ? _room : _noRoom;

  void place(
    DeviceViewport viewport, {
    required DeviceRoom room,
    required double scroll,
  }) {
    _roomOf = viewport;
    _room = room;
    notifyListeners();
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (horizontal.hasClients) horizontal.jumpTo(scroll);
    });
  }

  @override
  void dispose() {
    vertical.dispose();
    horizontal.dispose();
    super.dispose();
  }
}

class DeviceResizeHandles extends StatefulWidget {
  const DeviceResizeHandles({
    super.key,
    required this.viewport,
    required this.drawn,
    required this.scroll,
    required this.area,
    required this.onChanged,
  });

  final DeviceViewport viewport;
  final Rect drawn;
  final DeviceScroll scroll;
  final Size area;
  final ValueChanged<DeviceViewport> onChanged;

  @override
  State<DeviceResizeHandles> createState() => _DeviceResizeHandlesState();
}

class _DeviceResizeHandlesState extends State<DeviceResizeHandles> {
  ({
    DeviceResizeEdge edge,
    Offset from,
    DeviceViewport start,
    DeviceRoom room,
    double scroll,
  })?
  _drag;
  DeviceResizeEdge? _hovered;
  DeviceResizeEdge? _focused;
  Timer? _stepEnd;
  var _stepping = false;

  @override
  void dispose() {
    _stepEnd?.cancel();
    super.dispose();
  }

  void _stepped() {
    _stepEnd?.cancel();
    _stepEnd = Timer(_stepSettle, () => setState(() => _stepping = false));
    setState(() => _stepping = true);
  }

  void _start(DeviceResizeEdge edge, DragStartDetails details) => setState(() {
    _drag = (
      edge: edge,
      from: details.globalPosition,
      start: widget.viewport,
      room: widget.scroll.roomFor(widget.viewport),
      scroll: widget.scroll.offset.dx,
    );
  });

  void _update(DragUpdateDetails details) {
    final drag = _drag;
    if (drag == null) return;
    final start = drag.start;
    final size = resizeFromRail(
      (width: start.width, height: start.height),
      details.globalPosition - drag.from,
      widget.area,
      drag.edge,
      aspectRatio: start.aspectRatio,
    );
    _resized(
      drag.edge,
      start,
      size.width == start.width && size.height == start.height
          ? start
          : (
              width: size.width,
              height: size.height,
              preset: null,
              aspectRatio: start.aspectRatio,
            ),
      drag.room,
      drag.scroll,
    );
  }

  void _resized(
    DeviceResizeEdge edge,
    DeviceViewport start,
    DeviceViewport next,
    DeviceRoom room,
    double scroll,
  ) {
    widget.onChanged(next);
    final grownWidth = (next.width - start.width).toDouble();
    final grownHeight = (next.height - start.height).toDouble();
    var left = room.left;
    var right = room.right;
    var bottom = room.bottom;
    var x = scroll;
    if (start.width > widget.area.width) {
      if (edge.sx < 0) {
        final moved = westFollow(
          slack: room.left,
          scroll: scroll,
          inward: -grownWidth,
        );
        left = moved.slack;
        x = moved.scroll;
      } else if (edge.sx > 0) {
        right = trailingFollow(room.right, grownWidth);
      }
    }
    if (start.height > widget.area.height && edge.sy > 0) {
      bottom = trailingFollow(room.bottom, grownHeight);
    }
    widget.scroll.place(
      next,
      room: (left: left, right: right, bottom: bottom),
      scroll: x,
    );
  }

  void _finish() => setState(() => _drag = null);

  KeyEventResult _key(DeviceResizeEdge edge, KeyEvent event) {
    if (event is! KeyDownEvent && event is! KeyRepeatEvent) {
      return KeyEventResult.ignored;
    }
    final step = HardwareKeyboard.instance.isShiftPressed ? 50.0 : 10.0;
    final delta = switch (event.logicalKey) {
      LogicalKeyboardKey.arrowLeft when edge.sx != 0 => Offset(-step, 0),
      LogicalKeyboardKey.arrowRight when edge.sx != 0 => Offset(step, 0),
      LogicalKeyboardKey.arrowUp when edge.sy != 0 => Offset(0, -step),
      LogicalKeyboardKey.arrowDown when edge.sy != 0 => Offset(0, step),
      _ => null,
    };
    if (delta == null) return KeyEventResult.ignored;
    final start = widget.viewport;
    final size = resizeFreeform(
      (width: start.width, height: start.height),
      delta,
      edge,
      aspectRatio: start.aspectRatio,
    );
    if (size.width != start.width || size.height != start.height) {
      _resized(
        edge,
        start,
        (
          width: size.width,
          height: size.height,
          preset: null,
          aspectRatio: start.aspectRatio,
        ),
        widget.scroll.roomFor(start),
        widget.scroll.offset.dx,
      );
      _stepped();
    }
    return KeyEventResult.handled;
  }

  @override
  Widget build(BuildContext context) => Stack(
    clipBehavior: Clip.none,
    children: [
      for (final edge in DeviceResizeEdge.values) _handle(context, edge),
      if (_drag != null || _stepping) _sizeBadge(context),
    ],
  );

  Widget _sizeBadge(BuildContext context) {
    final ws = context.ws;
    final viewport = widget.viewport;
    return Positioned(
      left: widget.drawn.center.dx,
      top: widget.drawn.top + deviceHandleRail,
      child: FractionalTranslation(
        translation: const Offset(-0.5, 0),
        child: IgnorePointer(
          child: DecoratedBox(
            decoration: BoxDecoration(
              color: ws.surface,
              borderRadius: BorderRadius.circular(WsMetrics.radiusMd),
              border: Border.all(color: ws.border),
              boxShadow: ws.shadow,
            ),
            child: Padding(
              padding: const EdgeInsets.symmetric(
                horizontal: WsMetrics.space3,
                vertical: WsMetrics.space1,
              ),
              child: Text(
                '${viewport.width} × ${viewport.height}',
                style: TextStyle(
                  fontSize: WsMetrics.fsCaption,
                  fontWeight: WsMetrics.fwMedium,
                  fontFeatures: const [FontFeature.tabularFigures()],
                  color: ws.text,
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }

  Widget _handle(BuildContext context, DeviceResizeEdge edge) {
    final ws = context.ws;
    final lit = _drag?.edge == edge || _focused == edge;
    final color = lit
        ? ws.text
        : _hovered == edge
        ? ws.text.withValues(alpha: 0.85)
        : ws.textMuted.withValues(alpha: 0.55);
    final fade = MediaQuery.disableAnimationsOf(context)
        ? Duration.zero
        : _gripFade;
    return Positioned.fromRect(
      rect: _rect(edge).inflate(_reach),
      child: Semantics(
        button: true,
        label: '${_label(edge)}. Use arrow keys to resize.',
        child: MouseRegion(
          cursor: _cursor(edge),
          onEnter: (_) => setState(() => _hovered = edge),
          onExit: (_) => setState(() {
            if (_hovered == edge) _hovered = null;
          }),
          child: GestureDetector(
            key: Key('viewport resize ${edge.name}'),
            behavior: HitTestBehavior.opaque,
            onPanStart: (details) => _start(edge, details),
            onPanUpdate: _update,
            onPanEnd: (_) => _finish(),
            onPanCancel: _finish,
            child: Focus(
              onFocusChange: (focused) => setState(() {
                if (focused) {
                  _focused = edge;
                } else if (_focused == edge) {
                  _focused = null;
                }
              }),
              onKeyEvent: (_, event) => _key(edge, event),
              child: Padding(
                padding: const EdgeInsets.all(_reach),
                child: Container(
                  key: Key('viewport resize ${edge.name} rail'),
                  alignment: Alignment.center,
                  decoration: BoxDecoration(
                    color: _focused == edge
                        ? ws.text.withValues(alpha: 0.04)
                        : null,
                  ),
                  child: _glyph(edge, color, fade),
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }

  Rect _rect(DeviceResizeEdge edge) {
    final drawn = widget.drawn;
    return Rect.fromLTWH(
      edge.sx < 0
          ? drawn.left - deviceHandleRail
          : edge.sx > 0
          ? drawn.right
          : drawn.left,
      edge.sy > 0 ? drawn.bottom : drawn.top,
      edge.sx == 0 ? drawn.width : deviceHandleRail,
      edge.sy == 0 ? drawn.height : deviceHandleRail,
    );
  }

  MouseCursor _cursor(DeviceResizeEdge edge) => switch (edge) {
    DeviceResizeEdge.west ||
    DeviceResizeEdge.east => SystemMouseCursors.resizeLeftRight,
    DeviceResizeEdge.south => SystemMouseCursors.resizeUpDown,
    DeviceResizeEdge.southWest => SystemMouseCursors.resizeUpRightDownLeft,
    DeviceResizeEdge.southEast => SystemMouseCursors.resizeUpLeftDownRight,
  };

  String _label(DeviceResizeEdge edge) => switch (edge) {
    DeviceResizeEdge.west => 'Resize browser viewport from left edge',
    DeviceResizeEdge.east => 'Resize browser viewport from right edge',
    DeviceResizeEdge.south => 'Resize browser viewport from bottom edge',
    DeviceResizeEdge.southWest =>
      'Resize browser viewport from bottom-left corner',
    DeviceResizeEdge.southEast =>
      'Resize browser viewport from bottom-right corner',
  };

  Widget _glyph(DeviceResizeEdge edge, Color color, Duration fade) {
    final key = Key('viewport resize ${edge.name} grip');
    Widget bar(double width, double height) => AnimatedContainer(
      duration: fade,
      width: width,
      height: height,
      decoration: BoxDecoration(
        color: color,
        borderRadius: BorderRadius.circular(1),
      ),
    );
    if (edge.sy == 0) {
      return Row(
        key: key,
        mainAxisSize: MainAxisSize.min,
        spacing: 1,
        children: [bar(1, 24), bar(1, 24)],
      );
    }
    if (edge.sx == 0) {
      return Column(
        key: key,
        mainAxisSize: MainAxisSize.min,
        spacing: 1,
        children: [bar(24, 1), bar(24, 1)],
      );
    }
    final corner = SizedBox(
      key: key,
      width: 12,
      height: 12,
      child: Stack(
        clipBehavior: Clip.none,
        children: [
          Positioned(
            bottom: 3,
            left: 0,
            child: Transform.rotate(angle: -math.pi / 4, child: bar(12, 1)),
          ),
          Positioned(
            bottom: 0,
            left: 5,
            child: Transform.rotate(angle: -math.pi / 4, child: bar(8, 1)),
          ),
        ],
      ),
    );
    return edge.sx < 0 ? Transform.flip(flipX: true, child: corner) : corner;
  }
}
