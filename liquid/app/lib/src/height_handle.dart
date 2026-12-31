import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'theme/theme.dart';
import 'theme/tokens.g.dart';

class const HeightHandle({
  super.key,
  required final String label,
  required final double height,
  required final double min,
  required final double max,
  required final ValueChanged<double> onResize,
  final ValueChanged<double?>? onDrag,
  final VoidCallback? onReset,
  final double step = 16,
  final bool focusable = false,
  final bool horizontal = false,
}) extends StatefulWidget {
  @override
  State<HeightHandle> createState() => _HeightHandleState();
}

class _HeightHandleState() extends State<HeightHandle> {
  double? _dragged;
  var _hovered = false;
  var _focused = false;

  double _bounded(double height) => height.clamp(widget.min, widget.max);

  void _resize(double height) => widget.onResize(_bounded(height));

  void _drag(DragUpdateDetails details) {
    final dragged =
        (_dragged ?? widget.height) +
        (widget.horizontal ? details.delta.dx : details.delta.dy);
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
    if (event is KeyUpEvent) return .ignored;
    switch (event.logicalKey) {
      case .arrowLeft when widget.horizontal:
      case .arrowUp when !widget.horizontal:
        _resize(widget.height - widget.step);
      case .arrowRight when widget.horizontal:
      case .arrowDown when !widget.horizontal:
        _resize(widget.height + widget.step);
      case .home:
        _resize(widget.min);
      case .end:
        _resize(widget.max);
      case .enter when widget.onReset != null:
        widget.onReset!();
      default:
        return .ignored;
    }
    return .handled;
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    String heard(double height) => '${_bounded(height).round()}';
    final grip = MouseRegion(
      cursor: widget.horizontal
          ? SystemMouseCursors.resizeLeftRight
          : SystemMouseCursors.resizeUpDown,
      onEnter: (_) => setState(() => _hovered = true),
      onExit: (_) => setState(() => _hovered = false),
      child: GestureDetector(
        behavior: .opaque,
        excludeFromSemantics: true,
        onVerticalDragUpdate: widget.horizontal ? null : _drag,
        onVerticalDragEnd: widget.horizontal ? null : _dragEnd,
        onVerticalDragCancel: widget.horizontal ? null : _dragCancel,
        onHorizontalDragUpdate: widget.horizontal ? _drag : null,
        onHorizontalDragEnd: widget.horizontal ? _dragEnd : null,
        onHorizontalDragCancel: widget.horizontal ? _dragCancel : null,
        onDoubleTap: widget.onReset,
        child: SizedBox(
          width: widget.horizontal ? WsMetrics.space3 : null,
          height: widget.horizontal ? null : WsMetrics.space3,
          child: Center(
            child: Container(
              width: widget.horizontal ? 3 : 32,
              height: widget.horizontal ? 32 : 3,
              decoration: roundedBox(
                _focused
                    ? ws.focus
                    : _hovered
                    ? ws.textMuted
                    : widget.horizontal
                    ? Colors.transparent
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
