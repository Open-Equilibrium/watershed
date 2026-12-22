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
  needsYou,
  settingUp,
  connecting,
  waiting,
  limited,
  failed,
  planReady,
  woke,
  done,
  reconnecting,
  offline,
}

bool waitsOnYou(BridgeThreadSummary thread) => switch (thread.state) {
  BridgeThreadState.pendingApproval ||
  BridgeThreadState.awaitingInput ||
  BridgeThreadState.needsYou => true,
  _ => false,
};

bool canMarkUnread(BridgeThreadSummary thread) =>
    thread.placement.completedRun && !thread.running;

bool wokeUnseen(BridgeThreadSummary thread, DateTime now) {
  final placement = thread.placement;
  if (placement.settled) return false;
  final until = placement.snoozedUntilMs;
  final wokeAt = placement.raisedHand
      ? placement.raisedMs
      : until != null && until <= now.millisecondsSinceEpoch
      ? until
      : null;
  return wokeAt != null && (thread.visitedMs ?? 0) < wokeAt;
}

ThreadWord threadWord(SessionState state, HostThread listed) =>
    switch (_threadWord(state, listed)) {
      ThreadWord.working ||
      ThreadWord.settingUp ||
      ThreadWord.connecting ||
      ThreadWord.waiting when !state.answers(listed.address) =>
        state.reconnects(listed.address)
            ? ThreadWord.reconnecting
            : ThreadWord.offline,
      ThreadWord.none || ThreadWord.done
          when !state.isOpenThread(listed) &&
              wokeUnseen(listed.thread, state.clock()) =>
        ThreadWord.woke,
      final word => word,
    };

ThreadWord _threadWord(SessionState state, HostThread listed) {
  final open = state.isOpenThread(listed);
  if (open) {
    final request = state.thread.request.value;
    if (request?.approval != null) return ThreadWord.approval;
    if (request != null) return ThreadWord.input;
    if (state.thread.status.value == RunStatus.running) {
      return switch (listed.thread.state) {
        BridgeThreadState.connecting => ThreadWord.connecting,
        BridgeThreadState.waiting => ThreadWord.waiting,
        _ => ThreadWord.working,
      };
    }
  }
  return switch (listed.thread.state) {
    BridgeThreadState.pendingApproval => ThreadWord.approval,
    BridgeThreadState.awaitingInput => ThreadWord.input,
    BridgeThreadState.working => ThreadWord.working,
    BridgeThreadState.needsYou => ThreadWord.needsYou,
    BridgeThreadState.settingUp => ThreadWord.settingUp,
    BridgeThreadState.connecting => ThreadWord.connecting,
    BridgeThreadState.waiting => ThreadWord.waiting,
    BridgeThreadState.limited => ThreadWord.limited,
    BridgeThreadState.failed => ThreadWord.failed,
    BridgeThreadState.planReady => ThreadWord.planReady,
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
    ThreadWord.needsYou => ('Needs you', ws.warning),
    ThreadWord.settingUp => ('Setting up', ws.textMuted),
    ThreadWord.connecting => ('Connecting', ws.textMuted),
    ThreadWord.waiting => ('Waiting', ws.textMuted),
    ThreadWord.limited => ('Limited', ws.warning),
    ThreadWord.failed => ('Failed', ws.danger),
    ThreadWord.planReady => ('Plan Ready', ws.accent),
    ThreadWord.woke => ('Woke', ws.accent),
    ThreadWord.done => ('Completed', ws.success),
    ThreadWord.reconnecting => ('Reconnecting', ws.textMuted),
    ThreadWord.offline => ('Offline', ws.textMuted),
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
