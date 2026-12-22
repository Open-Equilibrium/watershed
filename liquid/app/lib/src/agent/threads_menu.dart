import 'dart:async';

import 'package:flutter/widgets.dart';

import '../controls.dart';
import '../format.dart';
import '../owned_subtree.dart';
import '../rust/api/session.dart';
import '../session/session_state.dart';
import '../session/thread_selection.dart';
import 'custom_snooze_dialog.dart';
import 'session_menus.dart';
import 'thread_menu.dart';
import 'thread_word.dart';

class ThreadsMenu {
  const ThreadsMenu({
    required this.context,
    required this.state,
    required this.selection,
    required this.now,
  });

  final BuildContext context;
  final SessionState state;
  final ThreadSelection selection;
  final DateTime now;

  Future<void> _run(Future<List<HostThread>> failed) async =>
      selection.keep(await failed);

  void _change(List<HostThread> threads, BridgeThreadChange change) =>
      unawaited(_run(state.changeThreads(threads, change)));

  void _snooze(List<HostThread> threads, DateTime until) =>
      unawaited(_run(state.snoozeThreads(threads, until)));

  Future<void> _snoozeCustom(List<HostThread> threads) async {
    final wake = await showCustomSnooze(context, now);
    if (wake != null) _snooze(threads, wake);
  }

  Future<void> _delete(List<HostThread> threads) async {
    if (!asksBeforeDelete(state)) return _run(state.deleteThreads(threads));
    final confirmed = await showOwnedDialog<bool>(
      context: context,
      builder: (context) => DangerDialog(
        title: 'Delete ${plural(threads.length, 'thread')}?',
        action: 'Delete',
        children: [
          Text(
            'This permanently clears conversation history for these threads.',
            style: DangerDialog.text(context),
          ),
        ],
      ),
    );
    if (confirmed ?? false) await _run(state.deleteThreads(threads));
  }

  List<RowAction?> get actions {
    final threads = selection.threads;
    List<HostThread> where(bool Function(BridgeThreadSummary thread) test) => [
      for (final listed in threads)
        if (test(listed.thread)) listed,
    ];
    final pinned = where((thread) => thread.placement.pinned);
    final unsettled = where((thread) => !thread.placement.settled);
    final read = where(canMarkUnread);
    final titled = where((thread) => !thread.regeneratingTitle);
    final snoozable = threads.every(
      (listed) =>
          !listed.thread.placement.settled && !waitsOnYou(listed.thread),
    );
    return [
      if (pinned.isNotEmpty)
        RowAction(
          'Unpin (${pinned.length})',
          () => _change(pinned, BridgeThreadChange.unpin),
        ),
      if (snoozable)
        RowAction.submenu(
          'Snooze (${threads.length})',
          snoozeActions(
            state,
            now,
            (until) => _snooze(threads, until),
            () => unawaited(_snoozeCustom(threads)),
          ),
        ),
      RowAction(
        'Settle (${unsettled.length})',
        () => _change(unsettled, BridgeThreadChange.settle),
        enabled: unsettled.isNotEmpty,
        disabledReason: 'These threads are already settled.',
      ),
      if (read.isNotEmpty)
        RowAction(
          'Mark unread (${read.length})',
          () => _change(read, BridgeThreadChange.markUnread),
        ),
      if (titled.isNotEmpty) ...[
        null,
        RowAction(
          'Regenerate ${titled.length == 1 ? 'title' : 'titles'} '
          '(${titled.length})',
          () => _change(titled, BridgeThreadChange.regenerateTitle),
        ),
      ],
      null,
      RowAction(
        'Delete (${threads.length})',
        () => unawaited(_delete(threads)),
        danger: true,
      ),
    ];
  }
}
