import 'package:desktop_drop/desktop_drop.dart';
import 'package:flutter/material.dart';

import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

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
