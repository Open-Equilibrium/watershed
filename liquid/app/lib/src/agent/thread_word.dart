import 'package:flutter/material.dart';

import '../format.dart';
import '../rust/api/session.dart';
import '../rust/third_party/meta_harness_core/thread_placement.dart';
import '../session/session_state.dart';
import '../settings/snooze_options.dart';
import '../theme/theme.dart';
import 'thread_list.dart';

enum ThreadWord() {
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
  .pendingApproval || .awaitingInput || .needsYou => true,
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
      .working || .settingUp || .connecting || .waiting
          when !state.answers(listed.address) =>
        state.reconnects(listed.address) ? .reconnecting : .offline,
      .none || .done
          when !state.isOpenThread(listed) &&
              wokeUnseen(listed.thread, state.clock()) =>
        .woke,
      final word => word,
    };

ThreadWord _threadWord(SessionState state, HostThread listed) {
  final open = state.isOpenThread(listed);
  if (open) {
    final request = state.thread.request.value;
    if (request?.approval != null) return .approval;
    if (request != null) return .input;
    if (state.thread.status.value == RunStatus.running) {
      return switch (listed.thread.state) {
        .connecting => .connecting,
        .waiting => .waiting,
        _ => .working,
      };
    }
  }
  return switch (listed.thread.state) {
    .pendingApproval => .approval,
    .awaitingInput => .input,
    .working => .working,
    .needsYou => .needsYou,
    .settingUp => .settingUp,
    .connecting => .connecting,
    .waiting => .waiting,
    .limited => .limited,
    .failed => .failed,
    .planReady => .planReady,
    .completed => .done,
    null when listed.thread.running => .working,
    null => .none,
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
    .working => (_working(state, placement), ws.accent),
    .approval => ('Pending Approval', ws.warning),
    .input => ('Awaiting Input', ws.warning),
    .needsYou => ('Needs you', ws.warning),
    .settingUp => ('Setting up', ws.textMuted),
    .connecting => ('Connecting', ws.textMuted),
    .waiting => ('Waiting', ws.textMuted),
    .limited => ('Limited', ws.warning),
    .failed => ('Failed', ws.danger),
    .planReady => ('Plan Ready', ws.accent),
    .woke => ('Woke', ws.accent),
    .done => ('Completed', ws.success),
    .reconnecting => ('Reconnecting', ws.textMuted),
    .offline => ('Offline', ws.textMuted),
    .none when isSnoozed(placement, now) => (
      snoozeWakeLabel(placement.snoozedUntilMs!, now),
      ws.textFaint,
    ),
    .none => (
      thread.updatedMs == null ? '' : formatAgo(thread.updatedMs!, now),
      ws.textFaint,
    ),
  };
}

String _working(SessionState state, Placement placement) {
  final since = placement.workingSinceMs;
  return since == null
      ? 'Working'
      : 'Working ${formatWorkingDuration(state.clock().millisecondsSinceEpoch - since)}';
}
