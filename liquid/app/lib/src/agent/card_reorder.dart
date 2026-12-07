import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../theme/icons.dart';
import '../theme/theme.dart';

/// A block of the thread details card that moves: drag its handle onto another block to take that
/// block's place, or focus the handle and press ↑ or ↓ (T3 Code's blocks move the same ways).
class ReorderableBlock extends StatelessWidget {
  const ReorderableBlock({
    super.key,
    required this.id,
    required this.onDrop,
    required this.onStep,
    required this.child,
  });

  final String id;

  /// Moves the block dragged from `dragged` to the place of `target`.
  final void Function(String dragged, String target) onDrop;

  final void Function(String id, int step) onStep;

  final Widget child;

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

class _Handle extends StatefulWidget {
  const _Handle({required this.id, required this.onStep});

  final String id;
  final void Function(String id, int step) onStep;

  @override
  State<_Handle> createState() => _HandleState();
}

class _HandleState extends State<_Handle> {
  final _focus = FocusNode(debugLabel: 'block handle');
  bool _hovered = false;

  @override
  void dispose() {
    _focus.dispose();
    super.dispose();
  }

  KeyEventResult _key(FocusNode node, KeyEvent event) {
    if (event is! KeyDownEvent && event is! KeyRepeatEvent) {
      return KeyEventResult.ignored;
    }
    final step = switch (event.logicalKey) {
      LogicalKeyboardKey.arrowUp => -1,
      LogicalKeyboardKey.arrowDown => 1,
      _ => 0,
    };
    if (step == 0) return KeyEventResult.ignored;
    widget.onStep(widget.id, step);
    return KeyEventResult.handled;
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final grip = Focus(
      focusNode: _focus,
      onKeyEvent: _key,
      onFocusChange: (_) => setState(() {}),
      child: GestureDetector(
        key: Key('block-handle-${widget.id}'),
        behavior: HitTestBehavior.opaque,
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
