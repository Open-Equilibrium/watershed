import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../browser/browser_viewport.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'browser_pill.dart';

const deviceHandleRail = 10.0;
const _reach = 4.0;
const _gripFade = Duration(milliseconds: 150);
const _stepSettle = Duration(milliseconds: 150);

class const DeviceResizeHandles({
  super.key,
  required final DeviceViewport viewport,
  required final Rect drawn,
  required final double scale,
  required final Size area,
  required final ValueChanged<DeviceViewport> onChanged,
}) extends StatefulWidget {
  @override
  State<DeviceResizeHandles> createState() => _DeviceResizeHandlesState();
}

class _DeviceResizeHandlesState() extends State<DeviceResizeHandles> {
  ({DeviceResizeEdge edge, Offset from, DeviceViewport start, double scale})?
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
      scale: widget.scale,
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
      scale: drag.scale,
    );
    widget.onChanged(
      size.width == start.width && size.height == start.height
          ? start
          : withSize(start, size.width, size.height),
    );
  }

  void _finish() => setState(() => _drag = null);

  KeyEventResult _key(DeviceResizeEdge edge, KeyEvent event) {
    if (event is! KeyDownEvent && event is! KeyRepeatEvent) {
      return .ignored;
    }
    final step = HardwareKeyboard.instance.isShiftPressed ? 50.0 : 10.0;
    final delta = switch (event.logicalKey) {
      .arrowLeft when edge.sx != 0 => Offset(-step, 0),
      .arrowRight when edge.sx != 0 => Offset(step, 0),
      .arrowUp when edge.sy != 0 => Offset(0, -step),
      .arrowDown when edge.sy != 0 => Offset(0, step),
      _ => null,
    };
    if (delta == null) return .ignored;
    final start = widget.viewport;
    final size = resizeFreeform(
      (width: start.width, height: start.height),
      delta,
      edge,
      aspectRatio: start.aspectRatio,
    );
    if (size.width != start.width || size.height != start.height) {
      widget.onChanged(withSize(start, size.width, size.height));
      _stepped();
    }
    return .handled;
  }

  @override
  Widget build(BuildContext context) => Stack(
    clipBehavior: .none,
    children: [
      for (final edge in DeviceResizeEdge.values) _handle(context, edge),
      if (_drag != null || _stepping) _sizeBadge(context),
    ],
  );

  Widget _sizeBadge(BuildContext context) {
    final viewport = widget.viewport;
    return Positioned(
      left: widget.drawn.center.dx,
      top: widget.drawn.top + deviceHandleRail,
      child: FractionalTranslation(
        translation: const Offset(-0.5, 0),
        child: IgnorePointer(
          child: BrowserPill(
            text: '${viewport.width} × ${viewport.height}',
            fontSize: WsMetrics.fsCaption,
            radius: WsMetrics.radius,
            tabular: true,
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
            behavior: .opaque,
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
                padding: const .all(_reach),
                child: Container(
                  key: Key('viewport resize ${edge.name} rail'),
                  alignment: .center,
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
    return .fromLTWH(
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
    .west || .east => SystemMouseCursors.resizeLeftRight,
    .south => SystemMouseCursors.resizeUpDown,
    .southWest => SystemMouseCursors.resizeUpRightDownLeft,
    .southEast => SystemMouseCursors.resizeUpLeftDownRight,
  };

  String _label(DeviceResizeEdge edge) => switch (edge) {
    .west => 'Resize browser viewport from left edge',
    .east => 'Resize browser viewport from right edge',
    .south => 'Resize browser viewport from bottom edge',
    .southWest => 'Resize browser viewport from bottom-left corner',
    .southEast => 'Resize browser viewport from bottom-right corner',
  };

  Widget _glyph(DeviceResizeEdge edge, Color color, Duration fade) {
    final key = Key('viewport resize ${edge.name} grip');
    Widget bar(double width, double height) => AnimatedContainer(
      duration: fade,
      width: width,
      height: height,
      decoration: BoxDecoration(color: color, borderRadius: .circular(1)),
    );
    if (edge.sy == 0) {
      return Row(
        key: key,
        mainAxisSize: .min,
        spacing: 1,
        children: [bar(1, 24), bar(1, 24)],
      );
    }
    if (edge.sx == 0) {
      return Column(
        key: key,
        mainAxisSize: .min,
        spacing: 1,
        children: [bar(24, 1), bar(24, 1)],
      );
    }
    final corner = SizedBox(
      key: key,
      width: 12,
      height: 12,
      child: Stack(
        clipBehavior: .none,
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
