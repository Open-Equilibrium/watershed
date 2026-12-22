import 'package:flutter/material.dart';

import '../format.dart';
import '../rust/api/session.dart';
import '../session/session_state.dart';
import '../settings/snooze_options.dart';
import '../theme/theme.dart';
import 'thread_list.dart';

enum ThreadWord {
  none,
  working,
  approval,
  input,
  settingUp,
  waiting,
  failed,
  done,
}

ThreadWord threadWord(SessionState state, HostThread listed) {
  final open = state.isOpenThread(listed);
  if (open) {
    final request = state.thread.request.value;
    if (request?.approval != null) return ThreadWord.approval;
    if (request != null) return ThreadWord.input;
    if (state.thread.status.value == RunStatus.running) {
      return ThreadWord.working;
    }
  }
  return switch (listed.thread.state) {
    BridgeThreadState.pendingApproval => ThreadWord.approval,
    BridgeThreadState.awaitingInput => ThreadWord.input,
    BridgeThreadState.working => ThreadWord.working,
    BridgeThreadState.connecting => ThreadWord.settingUp,
    BridgeThreadState.waiting => ThreadWord.waiting,
    BridgeThreadState.failed => ThreadWord.failed,
    BridgeThreadState.completed => ThreadWord.done,
    null when listed.thread.running => ThreadWord.working,
    null => ThreadWord.none,
  };
}

(String, Color) threadWordLabel(
  BuildContext context,
  SessionState state,
  HostThread listed,
  DateTime now,
) {
  final ws = context.ws;
  final thread = listed.thread;
  final placement = thread.placement;
  return switch (threadWord(state, listed)) {
    ThreadWord.working => (_working(state, placement), ws.accent),
    ThreadWord.approval => ('Pending Approval', ws.warning),
    ThreadWord.input => ('Awaiting Input', ws.warning),
    ThreadWord.settingUp => ('Connecting', ws.textMuted),
    ThreadWord.waiting => ('Waiting', ws.textMuted),
    ThreadWord.failed => ('Failed', ws.danger),
    ThreadWord.done => ('Completed', ws.success),
    ThreadWord.none when isSnoozed(placement, now) => (
      snoozeWakeLabel(placement.snoozedUntilMs!, now),
      ws.textFaint,
    ),
    ThreadWord.none => (
      thread.updatedMs == null ? '' : formatAgo(thread.updatedMs!, now),
      ws.textFaint,
    ),
  };
}

String _working(SessionState state, BridgeThreadPlacement placement) {
  final since = placement.workingSinceMs;
  return since == null
      ? 'Working'
      : 'Working ${formatWorkingDuration(state.clock().millisecondsSinceEpoch - since)}';
}
