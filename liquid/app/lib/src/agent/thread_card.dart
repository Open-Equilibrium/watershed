import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../format.dart';
import '../rust/api/session.dart';
import '../session/projects.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/machine_icon.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/open_aside.dart';
import 'side_row.dart';
import 'custom_snooze_dialog.dart';
import 'statistics_chart.dart';
import 'move_thread_dialog.dart';
import 'session_menus.dart';
import '../settings/snooze_options.dart';
import 'thread_list.dart';
import 'ticking.dart';

enum _StateWord {
  none,
  working,
  approval,
  input,
  settingUp,
  waiting,
  failed,
  done,
}

_StateWord _stateWord(SessionState state, HostThread listed) {
  final open = state.isOpenThread(listed);
  if (open) {
    final request = state.thread.request.value;
    if (request?.approval != null) return _StateWord.approval;
    if (request != null) return _StateWord.input;
    if (state.thread.status.value == RunStatus.running) {
      return _StateWord.working;
    }
  }
  return switch (listed.thread.state) {
    BridgeThreadState.pendingApproval => _StateWord.approval,
    BridgeThreadState.awaitingInput => _StateWord.input,
    BridgeThreadState.working => _StateWord.working,
    BridgeThreadState.connecting => _StateWord.settingUp,
    BridgeThreadState.waiting => _StateWord.waiting,
    BridgeThreadState.failed => _StateWord.failed,
    BridgeThreadState.completed => _StateWord.done,
    null when listed.thread.running => _StateWord.working,
    null => _StateWord.none,
  };
}

class ThreadCard extends StatelessWidget {
  const ThreadCard({
    super.key,
    required this.state,
    required this.listed,
    required this.now,
    required this.selected,
    required this.onShow,
    this.onMove,
  });

  final SessionState state;
  final HostThread listed;
  final DateTime now;
  final bool selected;
  final VoidCallback? onShow;
  final void Function(HostThread listed)? onMove;

  BridgeThreadSummary get thread => listed.thread;

  BridgeThreadPlacement get placement => thread.placement;

  bool get _snoozed => isSnoozed(placement, now);

  void _change(BridgeThreadChange change) =>
      unawaited(state.changeThread(listed, change));

  void _open() {
    if (!state.isOpenThread(listed)) unawaited(state.openListed(listed));
    onShow?.call();
  }

  void _rename() {
    if (state.isOpenThread(listed)) {
      state.thread.renaming.value = true;
      return;
    }
    unawaited(state.openListed(listed, renameOnAttach: true));
    onShow?.call();
  }

  Future<void> _customSnooze(BuildContext context) async {
    final wake = await showCustomSnooze(context, now);
    if (wake != null) await state.snoozeThread(listed, wake);
  }

  void _copy(String text) =>
      unawaited(Clipboard.setData(ClipboardData(text: text)));

  List<RowAction?> _actions(BuildContext context) {
    final presets = snoozeMenu(
      state.snoozePresets.value ?? defaultSnoozePresets,
      now,
    );
    final open = state.thread;
    final waiting =
        thread.state == BridgeThreadState.pendingApproval ||
        thread.state == BridgeThreadState.awaitingInput;
    return [
      openInNewTab(context, _open),
      null,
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
          RowAction('Custom…', () => unawaited(_customSnooze(context))),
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
      if (selected) ...[
        null,
        RowAction('Export record', () => exportSessionRecord(state, open)),
      ],
      null,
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
  }

  (String, Color) _label(BuildContext context) {
    final ws = context.ws;
    final word = _stateWord(state, listed);
    return switch (word) {
      _StateWord.working => (_working(), ws.accent),
      _StateWord.approval => ('Pending Approval', ws.warning),
      _StateWord.input => ('Awaiting Input', ws.warning),
      _StateWord.settingUp => ('Connecting', ws.textMuted),
      _StateWord.waiting => ('Waiting', ws.textMuted),
      _StateWord.failed => ('Failed', ws.danger),
      _StateWord.done => ('Completed', ws.success),
      _StateWord.none when _snoozed => (
        snoozeWakeLabel(placement.snoozedUntilMs!, now),
        ws.textFaint,
      ),
      _StateWord.none => (_time(), ws.textFaint),
    };
  }

  String _working() {
    final since = thread.placement.workingSinceMs;
    return since == null
        ? 'Working'
        : 'Working ${formatWorkingDuration(state.clock().millisecondsSinceEpoch - since)}';
  }

  String _time() {
    final updated = thread.updatedMs;
    return updated == null ? '' : formatAgo(updated, now);
  }

  static Widget _soft(bool tide, Widget child) =>
      tide ? SoftStart(child: child) : child;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final tide = selected && state.thread.sessionBuiltIn.value;
    final project = state.isNoProject(listed)
        ? 'No project'
        : projectName(listed.root);
    return RowMenu(
      actions: _actions(context),
      builder: (context, menu, shown) => Tooltip(
        waitDuration: const Duration(milliseconds: 600),
        preferBelow: false,
        decoration: statisticsTipDecoration(context.ws),
        padding: statisticsTipPadding,
        richMessage: _hoverCard(context, project),
        child: Semantics(
          selected: selected,
          child: SideTap(
            key: Key('session-${thread.id}'),
            onTap: _open,
            child: Ink(
              decoration: ShapeDecoration(
                color: selected && !tide ? ws.hover : null,
                shape: sideRowShape,
              ),
              child: _soft(
                tide,
                Padding(
                  padding: EdgeInsetsDirectional.fromSTEB(
                    sideInset,
                    WsMetrics.space2,
                    sideInset,
                    WsMetrics.space2,
                  ),
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Row(
                        children: [
                          Expanded(
                            child: Text(
                              project,
                              maxLines: 1,
                              overflow: TextOverflow.ellipsis,
                              style: smallStyle(ws.textFaint),
                            ),
                          ),
                          Expanded(
                            child: Stack(
                              alignment: Alignment.centerRight,
                              children: [
                                Opacity(
                                  opacity: shown ? 0 : 1,
                                  child: Ticking(
                                    active:
                                        _stateWord(state, listed) ==
                                        _StateWord.working,
                                    builder: (context) {
                                      final (text, color) = _label(context);
                                      return Text(
                                        text,
                                        maxLines: 1,
                                        overflow: TextOverflow.ellipsis,
                                        style: smallStyle(color),
                                      );
                                    },
                                  ),
                                ),
                                menu,
                              ],
                            ),
                          ),
                        ],
                      ),
                      Row(
                        spacing: WsMetrics.space2,
                        children: [
                          Expanded(
                            child: Text(
                              thread.title,
                              maxLines: 1,
                              overflow: TextOverflow.ellipsis,
                              style: tide
                                  ? const TextStyle(
                                      fontWeight: WsMetrics.fwSemibold,
                                    )
                                  : null,
                            ),
                          ),
                          ?_pullRequestBadge(context),
                        ],
                      ),
                      Row(
                        spacing: WsMetrics.space2,
                        children: [
                          MachineIcon(
                            listed.machine ?? 'server',
                            name: state.hostNameOf(listed.address),
                          ),
                          Flexible(
                            child: Text(
                              state.hostNameOf(listed.address),
                              maxLines: 1,
                              overflow: TextOverflow.ellipsis,
                              style: _small(ws),
                            ),
                          ),
                          if (thread.branch case final branch?) ...[
                            Text('·', style: _small(ws)),
                            Flexible(
                              child: Text(
                                branch,
                                maxLines: 1,
                                overflow: TextOverflow.ellipsis,
                                style: _small(ws),
                              ),
                            ),
                          ],
                        ],
                      ),
                    ],
                  ),
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }

  static TextStyle _small(WsPalette ws) => TextStyle(
    color: ws.textFaint,
    fontSize: WsMetrics.fsSmall,
    height: WsMetrics.lhSmall / WsMetrics.fsSmall,
  );

  Widget? _pullRequestBadge(BuildContext context) {
    final ws = context.ws;
    final (icon, color, kind) = switch (thread.pullRequest?.state) {
      BridgePullRequestState.open => (
        LucideIcons.gitPullRequest,
        ws.success,
        'Open',
      ),
      BridgePullRequestState.draft => (
        LucideIcons.gitPullRequestDraft,
        ws.textFaint,
        'Draft',
      ),
      _ => (null, null, null),
    };
    if (icon == null || color == null) return null;
    final number = thread.pullRequest!.number;
    return Semantics(
      label: '$kind pull request #$number',
      excludeSemantics: true,
      child: Row(
        mainAxisSize: MainAxisSize.min,
        spacing: WsMetrics.space1,
        children: [
          Icon(icon, size: WsMetrics.iconSm, color: color),
          Text('$number', style: smallStyle(color)),
        ],
      ),
    );
  }

  TextSpan _hoverCard(BuildContext context, String project) {
    final ws = context.ws;
    final style = statisticsTipStyle(ws).copyWith(height: 1.4);
    final faint = style.copyWith(color: ws.card.withValues(alpha: 0.72));
    return TextSpan(
      style: style,
      children: [
        TextSpan(
          text: thread.title,
          style: style.copyWith(fontWeight: WsMetrics.fwSemibold),
        ),
        TextSpan(text: '\n$project', style: faint),
        TextSpan(text: '\n${state.hostNameOf(listed.address)}', style: faint),
        if (thread.branch case final branch?)
          TextSpan(text: '\n$branch', style: faint),
        if (thread.worktree case final worktree?)
          TextSpan(text: '\n$worktree', style: faint),
        if (thread.pullRequest case final pr?)
          TextSpan(text: '\n${_pullRequestLine(pr)}', style: faint),
      ],
    );
  }
}

void _noAction() {}

String _pullRequestLine(BridgeThreadPullRequest pr) => [
  'Pull request #${pr.number}',
  switch (pr.state) {
    BridgePullRequestState.open => 'Open',
    BridgePullRequestState.draft => 'Draft',
    BridgePullRequestState.merged => 'Merged',
    BridgePullRequestState.closed => 'Closed',
  },
  ?switch (pr.checks) {
    BridgeChecksState.passing => 'Checks passing',
    BridgeChecksState.failing => 'Checks failing',
    BridgeChecksState.running => 'Checks running',
    BridgeChecksState.none => null,
  },
].join(' · ');

(String, Color) statusLabel(BuildContext context, RunStatus status) {
  final ws = context.ws;
  return switch (status) {
    RunStatus.idle => ('idle', ws.textFaint),
    RunStatus.running => ('running', ws.accent),
    RunStatus.waitingForYou => ('waiting', ws.warning),
  };
}
