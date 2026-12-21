import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../rust/api/thread.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

class _QueueIcon extends StatelessWidget {
  const _QueueIcon({
    required this.icon,
    required this.message,
    required this.onTap,
  });

  final IconData icon;
  final String message;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) => Tooltip(
    message: message,
    child: InkWell(
      onTap: onTap,
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space2),
        child: Icon(icon, size: 12, color: context.ws.textFaint),
      ),
    ),
  );
}

class ComposerQueue extends StatelessWidget {
  const ComposerQueue({
    super.key,
    required this.state,
    required this.turns,
    required this.editing,
    required this.onEdit,
    required this.onCancelEdit,
  });

  final SessionState state;
  final List<BridgeTurn> turns;

  final BridgeTurn? editing;
  final ValueChanged<BridgeTurn> onEdit;
  final VoidCallback onCancelEdit;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final small = smallStyle(ws.textFaint);
    return ConstrainedBox(
      constraints: const BoxConstraints(maxHeight: 56),
      child: ListView(
        shrinkWrap: true,
        children: [
          for (final (index, turn) in turns.indexed)
            Row(
              children: [
                Expanded(
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      ValueListenableBuilder(
                        valueListenable: state.thread.savingQueued,
                        builder: (context, saving, _) => Text(
                          saving.contains(turn.number)
                              ? 'Saving'
                              : 'Queued message ${index + 1} of ${turns.length}, not sent',
                          style: small,
                        ),
                      ),
                      Text(
                        turn.prompt,
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: compactStyle(ws.textMuted),
                      ),
                    ],
                  ),
                ),
                if (turn.number == editing?.number) ...[
                  Text('Editing in the composer', style: small),
                  GhostButton(label: 'Cancel', onPressed: onCancelEdit),
                ] else ...[
                  GhostButton(
                    label: 'Send now',
                    icon: LucideIcons.arrowUp,
                    onPressed: () =>
                        unawaited(state.thread.sendQueuedNow(turn)),
                  ),
                  _QueueIcon(
                    icon: LucideIcons.pencil,
                    message: 'Edit in the composer',
                    onTap: () => onEdit(turn),
                  ),
                  _QueueIcon(
                    icon: LucideIcons.x,
                    message: 'Remove from queue',
                    onTap: () => unawaited(state.thread.cancelQueued(turn)),
                  ),
                ],
              ],
            ),
        ],
      ),
    );
  }
}
