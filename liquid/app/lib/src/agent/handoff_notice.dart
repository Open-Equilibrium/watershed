import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../rust/api/handoff.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import 'handoff_dialog.dart';
import 'notice_box.dart';

class const HandoffNotice({
  super.key,
  required final SessionState state,
  required final BridgeHandoff handoff,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: .merge([
      state.agents.list,
      state.recent,
      state.thread.automations,
      state.thread.arrived,
    ]),
    builder: (context, _) => _notice(context),
  );

  Widget _notice(BuildContext context) {
    final machine = handoff.label;
    final thread = state.thread;
    final String title;
    String? description;
    String? actionLabel;
    VoidCallback? action;
    switch (handoff.state) {
      case .pending:
        title = 'Moving to $machine when this turn ends';
        description = [
          'Sending a message keeps it here instead.',
          if (thread.arrived.value.any((arrived) => arrived.starts))
            'Its Automations stay paused until you start them.',
        ].join(' ');
        actionLabel = 'Keep it here';
        action = () => unawaited(thread.cancelHandoff());
      case .departing:
        title = 'Moving to $machine…';
      case .departed:
        title = 'This thread continues on $machine';
        description = [
          'This copy is read-only.',
          if (state.agents.movedWith(thread))
            'Its Automations managed by Liquid are paused here; start them on '
                '$machine. Tasks created directly in T3 Code may still run '
                'here.',
        ].join(' ');
        actionLabel = 'Open on $machine';
        action = () => unawaited(state.openHandoffTarget(handoff));
      case .failed:
        title = 'Could not move to $machine';
        description = handoff.lastError;
        actionLabel = 'Try again';
        action = () => unawaited(handoffOpenThread(context, state));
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
