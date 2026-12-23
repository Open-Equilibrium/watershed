import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../rust/api/handoff.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import 'notice_box.dart';

class const HandoffNotice({
  super.key,
  required final SessionState state,
  required final BridgeHandoff handoff,
  required final VoidCallback onRetry,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final machine = handoff.label;
    final thread = state.thread;
    final String title;
    String? description;
    String? actionLabel;
    VoidCallback? action;
    switch (handoff.state) {
      case .pending:
        title = 'Moving to $machine when this turn ends';
        description = 'Sending a message keeps it here instead.';
        actionLabel = 'Keep it here';
        action = () => unawaited(thread.cancelHandoff());
      case .departing:
        title = 'Moving to $machine…';
      case .departed:
        title = 'This thread continues on $machine';
        description = 'This copy is read-only.';
        actionLabel = 'Open on $machine';
        action = () => unawaited(state.openHandoffTarget(handoff));
      case .failed:
        title = 'Could not move to $machine';
        description = handoff.lastError;
        actionLabel = 'Try again';
        action = onRetry;
    }
    final failed = handoff.state == .failed;
    return NoticeBox(
      icon: failed ? LucideIcons.triangleAlert : LucideIcons.monitor,
      iconColor: failed ? context.ws.danger : null,
      title: title,
      description: description,
      actions: [
        if (actionLabel != null && action != null)
          GhostButton(label: actionLabel, onPressed: action),
      ],
    );
  }
}
