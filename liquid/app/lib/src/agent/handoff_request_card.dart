import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../rust/api/timeline.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import 'handoff_dialog.dart';
import 'notice_box.dart';

class HandoffRequestCard extends StatefulWidget {
  const HandoffRequestCard({
    super.key,
    required this.state,
    required this.event,
    required this.request,
  });

  final SessionState state;
  final BridgeChatEvent event;
  final BridgeHandoffRequest request;

  @override
  State<HandoffRequestCard> createState() => _HandoffRequestCardState();
}

class _HandoffRequestCardState extends State<HandoffRequestCard> {
  bool _declining = false;

  Future<void> _decline() async {
    if (_declining) return;
    setState(() => _declining = true);
    await widget.state.thread.declineHandoff(widget.request.id);
    if (mounted) setState(() => _declining = false);
  }

  @override
  Widget build(BuildContext context) {
    final BridgeChatEvent(:to, :note) = widget.event;
    return NoticeBox(
      icon: LucideIcons.monitor,
      title: 'Move this thread to another agent host?',
      description: [
        'It moves with its conversation and its code, uncommitted changes included. This copy becomes read-only.',
        if (to != null) 'The agent suggests $to.',
        if (note != null) 'After the move it continues with: $note',
      ].join('\n'),
      actions: [
        GhostButton(
          label: 'Not now',
          onPressed: () => unawaited(_decline()),
        ),
        PrimaryButton(
          label: 'Move…',
          onPressed: _declining
              ? null
              : () => unawaited(
                  handoffOpenThread(
                    context,
                    widget.state,
                    request: widget.request,
                  ),
                ),
        ),
      ],
    );
  }
}
