import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import '../rust/api/session.dart';
import '../session/session_state.dart';
import '../settings/snooze_options.dart';
import '../controls.dart';
import '../links/thread_link.dart';
import '../menu.dart';
import '../theme/icons.dart';
import '../workspace/open_aside.dart';
import 'custom_snooze_dialog.dart';
import 'move_thread_dialog.dart';
import 'session_menus.dart';
import 'thread_list.dart';
import 'thread_word.dart';

List<RowAction?> snoozeActions(
  SessionState state,
  DateTime now,
  void Function(DateTime until) snooze,
  VoidCallback custom,
) => [
  for (final preset in snoozeMenu(
    state.snoozePresets.value ?? defaultSnoozePresets,
    now,
  ))
    RowAction(
      preset.label,
      () => snooze(preset.wake),
      detail: preset.when.isEmpty ? null : preset.when,
    ),
  null,
  RowAction('Custom…', custom),
];

void openCard(SessionState state, HostThread listed, VoidCallback? onShow) {
  if (!state.isOpenThread(listed)) unawaited(state.openListed(listed));
  onShow?.call();
}

class ThreadMenu {
  const ThreadMenu({
    required this.context,
    required this.state,
    required this.listed,
    required this.now,
    required this.shown,
    required this.onShow,
    this.onMove,
    this.onSelect,
  });

  final BuildContext context;
  final SessionState state;
  final HostThread listed;
  final DateTime now;
  final bool shown;
  final VoidCallback? onShow;
  final void Function(HostThread listed)? onMove;
  final VoidCallback? onSelect;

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

  List<RowAction?> get _snoozes => snoozeActions(
    state,
    now,
    (until) => unawaited(state.snoozeThread(listed, until)),
    () => unawaited(_customSnooze()),
  );

  List<Widget> get tools => [
    if (_snoozed)
      LiquidIconButton(
        icon: LucideIcons.alarmClock,
        tooltip: 'Wake thread',
        onPressed: () => _change(BridgeThreadChange.unsnooze),
      )
    else if (!placement.settled && !waitsOnYou(thread))
      MenuButton<RowAction>(
        icon: LucideIcons.alarmClock,
        tooltip: 'Snooze thread',
        entries: (choose) => menuEntries(_snoozes, choose),
        onSelected: (action) => action.onSelected(),
      ),
    LiquidIconButton(
      icon: placement.settled ? LucideIcons.undo2 : LucideIcons.check,
      tooltip: placement.settled ? 'Un-settle thread' : 'Settle thread',
      onPressed: () => _change(
        placement.settled
            ? BridgeThreadChange.unsettle
            : BridgeThreadChange.settle,
      ),
    ),
  ];

  RowAction get _pin => RowAction(
    placement.pinned ? 'Unpin thread' : 'Pin thread',
    () => _change(
      placement.pinned ? BridgeThreadChange.unpin : BridgeThreadChange.pin,
    ),
  );

  RowAction get _settle => RowAction(
    placement.settled ? 'Un-settle thread' : 'Settle thread',
    () => _change(
      placement.settled
          ? BridgeThreadChange.unsettle
          : BridgeThreadChange.settle,
    ),
  );

  RowAction get _snooze => _snoozed
      ? RowAction('Wake thread', () => _change(BridgeThreadChange.unsnooze))
      : waitsOnYou(thread)
      ? const RowAction(
          'Snooze',
          _noAction,
          enabled: false,
          disabledReason: 'This thread is waiting on you. Respond to the pending request before snoozing it.',
        )
      : RowAction.submenu('Snooze', _snoozes);

  List<RowAction> get _edits => [
    RowAction('Rename thread', _rename),
    RowAction(
      thread.regeneratingTitle ? 'Regenerating…' : 'Regenerate title',
      () => _change(BridgeThreadChange.regenerateTitle),
      enabled: !thread.regeneratingTitle,
      disabledReason: 'T3 is writing a new title for this thread.',
    ),
    if (canMarkUnread(thread))
      RowAction('Mark unread', () => _change(BridgeThreadChange.markUnread)),
  ];

  RowAction get _toProject => RowAction(
    'Move to project…',
    () => unawaited(moveThreadToProject(context, state, listed)),
    enabled: !thread.running,
    disabledReason: 'Stop the thread before moving it to a project.',
  );

  RowAction? get _intoProject =>
      state.isNoProject(listed) && thread.worktree != null
      ? RowAction(
          'Turn into project',
          () => unawaited(state.turnIntoProject(listed)),
          enabled: !thread.running,
          disabledReason: 'Stop the thread before turning it into a project.',
        )
      : null;

  RowAction get _elsewhere =>
      RowAction('Continue on another agent host…', () => onMove?.call(listed));

  RowAction? get _copyLink => switch (threadLinkOf((
    environment: listed.environment,
    thread: thread.id,
    message: null,
  ))) {
    final link? => RowAction('Copy link', () => _copy(link)),
    null => null,
  };

  RowAction get _copies => RowAction.submenu('Copy other', [
    RowAction('Path', () => _copy(thread.worktree ?? listed.root)),
    if (thread.branch case final branch?)
      RowAction('Branch', () => _copy(branch)),
    RowAction('Thread ID', () => _copy(thread.id)),
  ]);

  List<RowAction?> get _ends => [
    RowAction(
      thread.archived ? 'Unarchive' : 'Archive thread',
      () => unawaited(
        thread.archived
            ? state.archive(listed, archived: false)
            : confirmArchiveSession(context, state, listed),
      ),
      enabled: !thread.running,
    ),
    RowAction(
      asksBeforeDelete(state) ? 'Delete…' : 'Delete',
      () => unawaited(confirmDeleteSession(context, state, listed)),
      danger: true,
    ),
  ];

  RowAction get _export => RowAction(
    'Export record',
    () => exportSessionRecord(state, state.thread),
  );

  List<RowAction?> get actions => [
    openInNewTab(context, () => openCard(state, listed, onShow)),
    null,
    _pin,
    _settle,
    _snooze,
    null,
    ..._edits,
    if (_intoProject case final intoProject?)
      RowAction.submenu('Organize', [_toProject, intoProject])
    else
      _toProject,
    _elsewhere,
    null,
    if (onSelect case final onSelect?) RowAction('Select', onSelect),
    ?_copyLink,
    _copies,
    if (shown) ...[null, _export],
    null,
    ..._ends,
  ];

  List<RowAction?> headerActions({
    required VoidCallback onFind,
    required VoidCallback onNewThread,
    required void Function(ProjectPlace project) onProjectSettings,
  }) {
    final project = state.isNoProject(listed)
        ? null
        : (address: listed.address, root: listed.root);
    final autoSettle = !thread.signals.autoSettleOff;
    return [
      RowAction('Find in thread', onFind),
      if ((project, thread.branch) case (_?, final branch?))
        RowAction('New thread on $branch', () {
          onNewThread();
          state.newThreadOnBranch(listed);
        }),
      _pin,
      _settle,
      _snooze,
      null,
      ..._edits,
      _toProject,
      _elsewhere,
      ?_intoProject,
      RowAction.submenu('Auto-settle behavior', [
        RowAction(
          'Follow settings',
          () => _change(BridgeThreadChange.autoSettle),
          checked: autoSettle,
        ),
        RowAction(
          'Never',
          () => _change(BridgeThreadChange.neverAutoSettle),
          checked: !autoSettle,
        ),
      ]),
      null,
      ?_copyLink,
      _copies,
      _export,
      if (project != null)
        RowAction('Project settings', () => onProjectSettings(project)),
      ..._ends,
    ];
  }
}

void _noAction() {}
