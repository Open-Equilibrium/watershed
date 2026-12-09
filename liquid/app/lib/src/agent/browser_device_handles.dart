import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../browser/browser_viewport.dart';
import '../theme/theme.dart';

const _rail = 10.0;
const _reach = 4.0;

class DeviceResizeHandles extends StatefulWidget {
  const DeviceResizeHandles({
    super.key,
    required this.viewport,
    required this.drawn,
    required this.scale,
    required this.area,
    required this.aspectRatio,
    required this.onChanged,
  });

  final DeviceViewport viewport;
  final Rect drawn;
  final double scale;
  final Size area;
  final double? aspectRatio;
  final ValueChanged<DeviceViewport> onChanged;

  @override
  State<DeviceResizeHandles> createState() => _DeviceResizeHandlesState();
}

class _DeviceResizeHandlesState extends State<DeviceResizeHandles> {
  ({DeviceResizeEdge edge, Offset from, DeviceViewport start})? _drag;
  DeviceResizeEdge? _hovered;
  DeviceResizeEdge? _focused;

  void _start(DeviceResizeEdge edge, DragStartDetails details) => setState(() {
    _drag = (edge: edge, from: details.globalPosition, start: widget.viewport);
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
      zoom: widget.scale > 0 ? widget.scale : 1,
      aspectRatio: widget.aspectRatio,
    );
    widget.onChanged(
      size.width == start.width && size.height == start.height
          ? start
          : (width: size.width, height: size.height, preset: null),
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
      aspectRatio: widget.aspectRatio,
    );
    if (size.width != start.width || size.height != start.height) {
      widget.onChanged((width: size.width, height: size.height, preset: null));
    }
    return KeyEventResult.handled;
  }

  @override
  Widget build(BuildContext context) => Stack(
    children: [
      for (final edge in DeviceResizeEdge.values) _handle(context, edge),
    ],
  );

  Widget _handle(BuildContext context, DeviceResizeEdge edge) {
    final ws = context.ws;
    final lit = _drag?.edge == edge || _focused == edge;
    final color = lit
        ? ws.text
        : _hovered == edge
        ? ws.text.withValues(alpha: 0.85)
        : ws.textMuted.withValues(alpha: 0.55);
    return Positioned.fromRect(
      rect: _rect(edge).inflate(_reach),
      child: Semantics(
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
                child: Center(child: _glyph(edge, color)),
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
          ? drawn.left - _rail
          : edge.sx > 0
          ? drawn.right
          : drawn.left,
      edge.sy > 0 ? drawn.bottom : drawn.top,
      edge.sx == 0 ? drawn.width : _rail,
      edge.sy == 0 ? drawn.height : _rail,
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

  Widget _glyph(DeviceResizeEdge edge, Color color) {
    Widget bar(double width, double height) => Container(
      width: width,
      height: height,
      decoration: BoxDecoration(
        color: color,
        borderRadius: BorderRadius.circular(1),
      ),
    );
    if (edge.sy == 0) {
      return Row(
        mainAxisSize: MainAxisSize.min,
        spacing: 1,
        children: [bar(1, 24), bar(1, 24)],
      );
    }
    if (edge.sx == 0) {
      return Column(
        mainAxisSize: MainAxisSize.min,
        spacing: 1,
        children: [bar(24, 1), bar(24, 1)],
      );
    }
    final corner = SizedBox(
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
