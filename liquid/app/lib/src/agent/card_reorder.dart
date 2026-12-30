import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../controls.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';

class const ReorderableBlock({
  super.key,
  required final String id,
  required final void Function(String dragged, String target) onDrop,
  required final void Function(String id, int step) onStep,
  required final Widget child,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => DragTarget<String>(
    onWillAcceptWithDetails: (details) => details.data != id,
    onAcceptWithDetails: (details) => onDrop(details.data, id),
    builder: (context, candidates, rejected) => Stack(
      children: [
        child,
        Positioned(
          left: 0,
          top: 0,
          bottom: 0,
          child: _Handle(id: id, onStep: onStep),
        ),
      ],
    ),
  );
}

class const _Handle({
  required final String id,
  required final void Function(String id, int step) onStep,
}) extends StatefulWidget {
  @override
  State<_Handle> createState() => _HandleState();
}

class _HandleState() extends State<_Handle> {
  final _focus = FocusNode(debugLabel: 'block handle');
  bool _hovered = false;

  @override
  void dispose() {
    _focus.dispose();
    super.dispose();
  }

  KeyEventResult _key(FocusNode node, KeyEvent event) {
    if (event is! KeyDownEvent && event is! KeyRepeatEvent) {
      return .ignored;
    }
    final step = switch (event.logicalKey) {
      .arrowUp => -1,
      .arrowDown => 1,
      _ => 0,
    };
    if (step == 0) return .ignored;
    widget.onStep(widget.id, step);
    return .handled;
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final grip = Focus(
      focusNode: _focus,
      onKeyEvent: _key,
      onFocusChange: (_) => setState(() {}),
      child: TapButton(
        label: 'Move section',
        key: Key('block-handle-${widget.id}'),
        behavior: .opaque,
        onTap: () => _focus.requestFocus(),
        child: SizedBox(
          width: 12,
          child: Opacity(
            opacity: _hovered || _focus.hasFocus ? 1 : 0,
            child: Icon(
              LucideIcons.gripVertical,
              size: 12,
              color: ws.textFaint,
            ),
          ),
        ),
      ),
    );
    return MouseRegion(
      onEnter: (_) => setState(() => _hovered = true),
      onExit: (_) => setState(() => _hovered = false),
      child: Draggable<String>(
        data: widget.id,
        feedback: const SizedBox.shrink(),
        childWhenDragging: const SizedBox(width: 12),
        child: grip,
      ),
    );
  }
}
