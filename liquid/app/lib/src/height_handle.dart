import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'theme/theme.dart';
import 'theme/tokens.g.dart';

class HeightHandle extends StatefulWidget {
  const HeightHandle({
    super.key,
    required this.label,
    required this.height,
    required this.min,
    required this.max,
    required this.onResize,
    this.onDrag,
    this.onReset,
    this.step = 16,
    this.focusable = false,
  });

  final String label;
  final double height;
  final double min;
  final double max;
  final double step;
  final bool focusable;
  final ValueChanged<double> onResize;
  final ValueChanged<double?>? onDrag;
  final VoidCallback? onReset;

  @override
  State<HeightHandle> createState() => _HeightHandleState();
}

class _HeightHandleState extends State<HeightHandle> {
  double? _dragged;
  var _hovered = false;
  var _focused = false;

  double _bounded(double height) => height.clamp(widget.min, widget.max);

  void _resize(double height) => widget.onResize(_bounded(height));

  void _drag(DragUpdateDetails details) {
    final dragged = (_dragged ?? widget.height) + details.delta.dy;
    _dragged = dragged;
    (widget.onDrag ?? widget.onResize)(_bounded(dragged));
  }

  void _dragEnd(DragEndDetails _) {
    final dragged = _dragged;
    _dragged = null;
    if (dragged != null) _resize(dragged);
  }

  void _dragCancel() {
    _dragged = null;
    widget.onDrag?.call(null);
  }

  KeyEventResult _key(FocusNode _, KeyEvent event) {
    if (event is KeyUpEvent) return KeyEventResult.ignored;
    switch (event.logicalKey) {
      case LogicalKeyboardKey.arrowUp:
        _resize(widget.height - widget.step);
      case LogicalKeyboardKey.arrowDown:
        _resize(widget.height + widget.step);
      case LogicalKeyboardKey.home:
        _resize(widget.min);
      case LogicalKeyboardKey.end:
        _resize(widget.max);
      case LogicalKeyboardKey.enter when widget.onReset != null:
        widget.onReset!();
      default:
        return KeyEventResult.ignored;
    }
    return KeyEventResult.handled;
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    String heard(double height) => '${_bounded(height).round()}';
    final grip = MouseRegion(
      cursor: SystemMouseCursors.resizeUpDown,
      onEnter: (_) => setState(() => _hovered = true),
      onExit: (_) => setState(() => _hovered = false),
      child: GestureDetector(
        behavior: HitTestBehavior.opaque,
        excludeFromSemantics: true,
        onVerticalDragUpdate: _drag,
        onVerticalDragEnd: _dragEnd,
        onVerticalDragCancel: _dragCancel,
        onDoubleTap: widget.onReset,
        child: SizedBox(
          height: WsMetrics.space3,
          child: Center(
            child: Container(
              width: 32,
              height: 3,
              decoration: roundedBox(
                _focused
                    ? ws.focus
                    : _hovered
                    ? ws.textMuted
                    : ws.borderStrong,
              ),
            ),
          ),
        ),
      ),
    );
    return Semantics(
      container: true,
      slider: true,
      label: widget.label,
      value: heard(widget.height),
      increasedValue: heard(widget.height + widget.step),
      decreasedValue: heard(widget.height - widget.step),
      onIncrease: () => _resize(widget.height + widget.step),
      onDecrease: () => _resize(widget.height - widget.step),
      child: widget.focusable
          ? Focus(
              onKeyEvent: _key,
              onFocusChange: (focused) => setState(() => _focused = focused),
              child: grip,
            )
          : grip,
    );
  }
}
