import 'package:desktop_drop/desktop_drop.dart';
import 'package:flutter/material.dart';

import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'action_area.dart';

class ThreadDrop extends StatelessWidget {
  const ThreadDrop({
    super.key,
    required this.state,
    required this.thread,
    this.enabled = true,
    required this.child,
  });

  final SessionState state;
  final ThreadSession thread;
  final bool enabled;
  final Widget child;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: Listenable.merge([
      thread.request,
      thread.handoff,
      state.agents.open,
    ]),
    builder: (context, child) => ChatDrop(
      enabled:
          enabled &&
          !asksQuestions(thread.request.value) &&
          thread.handoff.value == null &&
          !state.agents.earlier,
      onPaths: (paths) =>
          state.attachPaths.value = [...state.attachPaths.value, ...paths],
      child: child!,
    ),
    child: child,
  );
}

class ChatDrop extends StatefulWidget {
  const ChatDrop({
    super.key,
    required this.enabled,
    required this.onPaths,
    required this.child,
  });

  final bool enabled;
  final ValueChanged<List<String>> onPaths;
  final Widget child;

  @override
  State<ChatDrop> createState() => _ChatDropState();
}

class _ChatDropState extends State<ChatDrop> {
  var _over = false;

  void _hover(bool over) {
    if (mounted && over != _over) setState(() => _over = over);
  }

  @override
  Widget build(BuildContext context) {
    final enabled =
        widget.enabled &&
        Visibility.of(context) &&
        (ModalRoute.isCurrentOf(context) ?? true);
    return DropTarget(
      enable: enabled,
      onDragEntered: (_) => _hover(true),
      onDragExited: (_) => _hover(false),
      onDragDone: (details) =>
          widget.onPaths([for (final item in details.files) item.path]),
      child: Stack(
        fit: StackFit.passthrough,
        children: [
          widget.child,
          if (_over && enabled)
            const Positioned.fill(child: IgnorePointer(child: _DropOverlay())),
        ],
      ),
    );
  }
}

class _DropOverlay extends StatelessWidget {
  const _DropOverlay();

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Container(
      margin: const EdgeInsets.all(WsMetrics.space3),
      alignment: Alignment.center,
      decoration: roundedBox(
        ws.accent.withValues(alpha: 0.035),
        border: ws.accent.withValues(alpha: 0.6),
        width: 2,
      ),
      child: Semantics(
        liveRegion: true,
        child: Container(
          padding: const EdgeInsets.symmetric(
            horizontal: WsMetrics.space5,
            vertical: WsMetrics.space3,
          ),
          decoration: BoxDecoration(
            color: ws.glassOpaque,
            border: Border.all(color: ws.borderStrong),
            borderRadius: BorderRadius.circular(WsMetrics.radiusRound),
          ),
          child: Row(
            mainAxisSize: MainAxisSize.min,
            spacing: WsMetrics.space3,
            children: [
              Icon(LucideIcons.paperclip, size: 16, color: ws.accent),
              Text('Drop files to attach', style: uiStyle(ws.text)),
            ],
          ),
        ),
      ),
    );
  }
}
