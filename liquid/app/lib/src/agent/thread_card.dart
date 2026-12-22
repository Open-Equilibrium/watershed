import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../controls.dart';
import '../rust/api/git.dart';
import '../rust/api/session.dart';
import '../session/projects.dart';
import '../session/session_state.dart';
import '../session/thread_search.dart';
import '../session/thread_selection.dart';
import '../theme/icons.dart';
import '../theme/machine_icon.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'host_pressure.dart';
import 'side_row.dart';
import 'statistics_chart.dart';
import 'session_menus.dart';
import 'thread_marks.dart';
import 'thread_menu.dart';
import 'thread_provider.dart';
import 'threads_menu.dart';
import 'thread_word.dart';
import 'ticking.dart';

class ThreadCard extends StatelessWidget {
  const ThreadCard({
    super.key,
    required this.state,
    required this.listed,
    required this.now,
    required this.selected,
    required this.onShow,
    this.onMove,
    this.marked = false,
    this.excerpt,
    this.selection,
  });

  final SessionState state;
  final HostThread listed;
  final DateTime now;
  final bool selected;
  final VoidCallback? onShow;
  final void Function(HostThread listed)? onMove;
  final bool marked;
  final ({BridgeThreadMatch match, List<String> words})? excerpt;
  final ThreadSelection? selection;

  BridgeThreadSummary get thread => listed.thread;

  static Widget _soft(bool tide, Widget child) =>
      tide ? SoftStart(child: child) : child;

  void _tapped() {
    final selection = this.selection;
    if (selection != null) {
      final keys = HardwareKeyboard.instance;
      if (keys.isShiftPressed) return selection.extendTo(listed);
      if (keys.isMetaPressed && selection.active) {
        return selection.toggle(listed);
      }
      selection.clear();
    }
    openCard(state, listed, onShow);
  }

  @override
  Widget build(BuildContext context) => ValueListenableBuilder(
    valueListenable: state.hostNotices.providers,
    builder: (context, _, _) => _card(context),
  );

  Widget _card(BuildContext context) {
    final ws = context.ws;
    final chosen = selection?.holds(listed) ?? false;
    final several = chosen && selection!.threads.length > 1;
    final tide = selected && state.thread.sessionBuiltIn.value;
    final project = state.isNoProject(listed)
        ? 'No project'
        : projectName(listed.root);
    final threadMenu = ThreadMenu(
      context: context,
      state: state,
      listed: listed,
      now: now,
      shown: selected,
      onShow: onShow,
      onMove: onMove,
      onSelect: selection == null || chosen
          ? null
          : () => selection!.add(listed),
    );
    return RowMenu(
      actions: several
          ? ThreadsMenu(
              context: context,
              state: state,
              selection: selection!,
              now: now,
            ).actions
          : threadMenu.actions,
      tools: threadMenu.tools,
      builder: (context, menu, shown) => Tooltip(
        waitDuration: const Duration(milliseconds: 600),
        preferBelow: false,
        decoration: statisticsTipDecoration(context.ws),
        padding: statisticsTipPadding,
        richMessage: _hoverCard(context, project),
        child: Semantics(
          selected: selected || chosen,
          child: SideTap(
            key: Key('session-${thread.id}'),
            onTap: _tapped,
            child: Ink(
              decoration: ShapeDecoration(
                color: chosen
                    ? ws.selected
                    : marked || selected && !tide
                    ? ws.hover
                    : null,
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
                                        threadWord(state, listed) ==
                                        ThreadWord.working,
                                    builder: (context) {
                                      final (text, color) = threadWordLabel(
                                        context,
                                        state,
                                        listed,
                                        now,
                                      );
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
                          if (thread.issues case final issues?
                              when issues.isNotEmpty)
                            LinkedIssueMark(issues: issues),
                          ?_pullRequestBadge(context),
                          if (thread.placement.pinned)
                            _PinMark(
                              onPressed: () => unawaited(
                                state.changeThread(
                                  listed,
                                  BridgeThreadChange.unpin,
                                ),
                              ),
                            ),
                        ],
                      ),
                      if (excerpt case final excerpt?)
                        _Excerpt(match: excerpt.match, words: excerpt.words),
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
                          ...workMarks(context, thread.signals),
                          HostPressureMark(state: state, listed: listed),
                          ThreadProviderMarks(state: state, listed: listed),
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
        for (final line in threadProviderLines(state, listed))
          TextSpan(text: '\n$line', style: faint),
        if (thread.pullRequest case final pr?)
          TextSpan(text: '\n${_pullRequestLine(pr)}', style: faint),
        for (final issue in thread.issues ?? const <BridgeLinkedIssue>[])
          TextSpan(text: '\n${issueLine(issue)}', style: faint),
        if (thread.signals.terminals case final count when count > 0)
          TextSpan(text: '\n${terminalLine(count)}', style: faint),
        if (threadPressure(state, listed) case final note?)
          TextSpan(text: '\n$note', style: faint),
      ],
    );
  }
}

class _PinMark extends StatelessWidget {
  const _PinMark({required this.onPressed});

  final VoidCallback onPressed;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return ChromeButton(
      label: 'Unpin thread',
      tooltip: 'Unpin thread',
      onPressed: onPressed,
      builder: (context, hovered, focused) => FocusRing(
        shown: focused,
        shape: const CircleBorder(),
        child: Icon(
          LucideIcons.pin,
          size: WsMetrics.iconSm,
          color: hovered || focused ? ws.text : ws.textFaint,
        ),
      ),
    );
  }
}

class _Excerpt extends StatelessWidget {
  const _Excerpt({required this.match, required this.words});

  final BridgeThreadMatch match;
  final List<String> words;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final snippet = match.snippet;
    final strong = smallStyle(ws.text, WsMetrics.fwSemibold);
    var at = 0;
    return Text.rich(
      TextSpan(
        children: [
          TextSpan(
            text: match.fromPerson ? 'You: ' : 'Agent: ',
            style: smallStyle(match.fromPerson ? ws.accent : ws.success),
          ),
          for (final range in wordRanges(snippet, words)) ...[
            TextSpan(text: snippet.substring(at, range.start)),
            TextSpan(
              text: snippet.substring(range.start, at = range.end),
              style: strong,
            ),
          ],
          TextSpan(text: snippet.substring(at)),
        ],
      ),
      maxLines: 1,
      overflow: TextOverflow.ellipsis,
      style: smallStyle(ws.textMuted),
    );
  }
}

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
