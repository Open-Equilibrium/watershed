import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../session/session_state.dart';
import '../session/unfinished_moves.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import 'notice_box.dart';

class const UnfinishedMoveNotice({
  super.key,
  required final SessionState state,
  required final HostUnfinishedMove unfinished,
  final VoidCallback? onOpen,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final (:address, host: _, :move, :arrived) = unfinished;
    final host = move.label;
    final open = switch (onOpen) {
      final onOpen? => GhostButton(
        label: 'Open on $host',
        focusable: true,
        onPressed: onOpen,
      ),
      null => null,
    };
    final again = GhostButton(
      label: 'Try again',
      focusable: true,
      onPressed: () => unawaited(state.finishMove(unfinished)),
    );
    if (move.trying) {
      return NoticeBox(
        icon: LucideIcons.monitor,
        title: 'Moving ${move.agent ?? 'the capability set'} to $host…',
        description: move.reason,
        actions: [?open, again],
      );
    }
    final from = state.hostLabel?.call(address) ?? state.hostNameOf(address);
    final missing = switch (move.agent) {
      null => 'it',
      _ when move.limited => 'its memory, Automations and capability set',
      _ => 'its memory and Automations',
    };
    final thread = switch (move.agent) {
      _ when arrived => 'This thread continues here',
      null => 'The thread continues there',
      _ => 'Its thread continues there',
    };
    return NoticeBox(
      icon: LucideIcons.triangleAlert,
      iconColor: context.ws.danger,
      title: switch (move.agent) {
        null => 'The capability set did not arrive on $host',
        final agent when arrived => '$agent is still on $from',
        final agent => '$agent could not move to $host',
      },
      description: move.reason,
      below: NoticeBox.detail(context, '$thread without $missing.'),
      actions: [?open, again],
    );
  }
}
