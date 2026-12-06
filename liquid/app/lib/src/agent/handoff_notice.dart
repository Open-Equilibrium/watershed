import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../rust/api/handoff.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

/// The notice for a thread's move to a linked machine, with T3 Code's wording for each state:
/// waiting for the turn to end, under way, moved, or failed.
class HandoffNotice extends StatelessWidget {
  const HandoffNotice({
    super.key,
    required this.state,
    required this.handoff,
    required this.onRetry,
  });

  final SessionState state;
  final BridgeHandoff handoff;
  final VoidCallback onRetry;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final machine = handoff.label;
    final String title;
    String? description;
    String? actionLabel;
    VoidCallback? action;
    switch (handoff.state) {
      case BridgeHandoffState.pending:
        title = 'Moving to $machine when this turn ends';
        description = 'Sending a message keeps it here instead.';
        actionLabel = 'Keep it here';
        action = () => unawaited(state.cancelHandoff());
      case BridgeHandoffState.departing:
        title = 'Moving to $machine…';
      case BridgeHandoffState.departed:
        title = 'This thread continues on $machine';
        description = 'This copy is read-only.';
        actionLabel = 'Open on $machine';
        action = () => unawaited(state.openHandoffTarget(handoff));
      case BridgeHandoffState.failed:
        title = 'Could not move to $machine';
        description = handoff.lastError;
        actionLabel = 'Try again';
        action = onRetry;
    }
    final failed = handoff.state == BridgeHandoffState.failed;
    return Container(
      padding: const EdgeInsets.all(WsMetrics.space3),
      decoration: BoxDecoration(
        color: ws.subtle,
        borderRadius: BorderRadius.circular(WsMetrics.radiusLg),
      ),
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Icon(
            failed ? LucideIcons.triangleAlert : LucideIcons.monitor,
            size: 16,
            color: failed ? ws.danger : ws.textFaint,
          ),
          const SizedBox(width: WsMetrics.space3),
          Expanded(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(
                  title,
                  style: TextStyle(
                    color: ws.text,
                    fontSize: WsMetrics.fsCompact,
                    fontWeight: FontWeight.w600,
                  ),
                ),
                if (description case final text?)
                  Text(
                    text,
                    style: TextStyle(
                      color: ws.textMuted,
                      fontSize: WsMetrics.fsSmall,
                    ),
                  ),
              ],
            ),
          ),
          if (actionLabel != null && action != null)
            GhostButton(label: actionLabel, onPressed: action),
        ],
      ),
    );
  }
}
