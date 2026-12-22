import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import '../rust/api/session.dart';
import '../session/session_state.dart';
import '../settings/snooze_options.dart';
import 'custom_snooze_dialog.dart';
import 'move_thread_dialog.dart';
import 'session_menus.dart';
import 'thread_list.dart';

class ThreadMenu {
  const ThreadMenu({
    required this.context,
    required this.state,
    required this.listed,
    required this.now,
    required this.shown,
    required this.onShow,
    this.onMove,
  });

  final BuildContext context;
  final SessionState state;
  final HostThread listed;
  final DateTime now;
  final bool shown;
  final VoidCallback? onShow;
  final void Function(HostThread listed)? onMove;

  BridgeThreadSummary get thread => listed.thread;

  BridgeThreadPlacement get placement => thread.placement;

  bool get _snoozed => isSnoozed(placement, now);

  void _change(BridgeThreadChange change) =>
      unawaited(state.changeThread(listed, change));

  void _rename() {
    if (state.isOpenThread(listed)) {
      state.thread.renaming.value = true;
      return;
    }
    unawaited(state.openListed(listed, renameOnAttach: true));
    onShow?.call();
  }

  Future<void> _customSnooze() async {
    final wake = await showCustomSnooze(context, now);
    if (wake != null) await state.snoozeThread(listed, wake);
  }

  void _copy(String text) =>
      unawaited(Clipboard.setData(ClipboardData(text: text)));

  List<RowAction?> get actions {
    final presets = snoozeMenu(
      state.snoozePresets.value ?? defaultSnoozePresets,
      now,
    );
    final open = state.thread;
    final waiting =
        thread.state == BridgeThreadState.pendingApproval ||
        thread.state == BridgeThreadState.awaitingInput;
    return [
      RowAction(
        placement.pinned ? 'Unpin thread' : 'Pin thread',
        () => _change(
          placement.pinned ? BridgeThreadChange.unpin : BridgeThreadChange.pin,
        ),
      ),
      RowAction(
        placement.settled ? 'Un-settle thread' : 'Settle thread',
        () => _change(
          placement.settled
              ? BridgeThreadChange.unsettle
              : BridgeThreadChange.settle,
        ),
      ),
      if (_snoozed)
        RowAction('Wake thread', () => _change(BridgeThreadChange.unsnooze))
      else if (waiting)
        const RowAction(
          'Snooze',
          _noAction,
          enabled: false,
          disabledReason: 'This thread is waiting on you. Respond to the pending request before snoozing it.',
        )
      else
        RowAction.submenu('Snooze', [
          for (final preset in presets)
            RowAction(
              preset.label,
              () => unawaited(state.snoozeThread(listed, preset.wake)),
              detail: preset.when.isEmpty ? null : preset.when,
            ),
          null,
          RowAction('Custom…', () => unawaited(_customSnooze())),
        ]),
      null,
      RowAction('Rename thread', _rename),
      RowAction(
        thread.regeneratingTitle ? 'Regenerating…' : 'Regenerate title',
        () => _change(BridgeThreadChange.regenerateTitle),
        enabled: !thread.regeneratingTitle,
        disabledReason: 'T3 is writing a new title for this thread.',
      ),
      if (placement.completedRun && !thread.running)
        RowAction('Mark unread', () => _change(BridgeThreadChange.markUnread)),
      RowAction(
        'Move to project…',
        () => unawaited(moveThreadToProject(context, state, listed)),
        enabled: !thread.running,
        disabledReason: 'Stop the thread before moving it to a project.',
      ),
      RowAction('Continue on another agent host…', () => onMove?.call(listed)),
      null,
      RowAction.submenu('Copy', [
        RowAction('Path', () => _copy(thread.worktree ?? listed.root)),
        if (thread.branch case final branch?)
          RowAction('Branch', () => _copy(branch)),
        RowAction('Thread ID', () => _copy(thread.id)),
      ]),
      if (shown) ...[
        null,
        RowAction('Export record', () => exportSessionRecord(state, open)),
      ],
      null,
      RowAction(
        thread.archived ? 'Unarchive' : 'Archive thread',
        () => unawaited(state.archive(listed, archived: !thread.archived)),
        enabled: !thread.running,
      ),
      RowAction(
        'Delete…',
        () => unawaited(confirmDeleteSession(context, state, listed)),
        danger: true,
      ),
    ];
  }
}

void _noAction() {}
