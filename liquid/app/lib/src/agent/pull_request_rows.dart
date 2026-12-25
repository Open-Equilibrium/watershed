import 'dart:async';

import 'package:flutter/material.dart';

import '../format.dart';
import '../menu.dart';
import '../rust/api/git.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/text_figures.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'confirm_action.dart';
import 'checkout_pull_request.dart';
import 'pull_request_actions.dart';
import 'pull_request_prompts.dart';
import 'pull_request_checks.dart';
import 'session_card_rows.dart';
import '../workspace/section/section_links.dart' show linkModifierHeld;
import 'session_menus.dart';

Future<bool> confirmMerge(
  BuildContext context,
  BridgePullRequestDetail detail,
  String method,
  String singular,
) => confirmAction(
  context,
  title: 'Merge $singular?',
  action: 'Merge',
  text:
      'This merges #${detail.number} with ${mergeMethodLabels[method] ?? method}.',
);

class const PullRequestRows({
  super.key,
  required final SessionState state,
  required final VoidCallback onOpen,
}) extends StatelessWidget {
  static BridgeLinkedPullRequest? _watchOf(
    HostThread? listed,
    BridgeBranchPullRequest pr,
  ) => listed?.thread.links
      ?.where((link) => link.watching && link.pullRequest.url == pr.url)
      .firstOrNull;

  @override
  Widget build(BuildContext context) => ValueListenableBuilder<GitState>(
    valueListenable: state.thread.git,
    builder: (context, git, _) => ValueListenableBuilder<BridgeGitStatus?>(
      valueListenable: git.status,
      builder: (context, status, _) {
        final pr = status?.pullRequest;
        if (status == null || pr == null) return const SizedBox.shrink();
        return ValueListenableBuilder(
          valueListenable: state.recent,
          builder: (context, _, _) => _PullRequestRow(
            key: ValueKey((git, pr.number)),
            state: state,
            git: git,
            terms: terminologyFor(status),
            pr: pr,
            watch: _watchOf(state.thread.listed, pr),
            onOpen: onOpen,
          ),
        );
      },
    ),
  );
}

class const _PullRequestRow({
  super.key,
  required final SessionState state,
  required final GitState git,
  required final Terminology terms,
  required final BridgeBranchPullRequest pr,
  required final BridgeLinkedPullRequest? watch,
  required final VoidCallback onOpen,
}) extends StatefulWidget {
  @override
  State<_PullRequestRow> createState() => _PullRequestRowState();
}

class _PullRequestRowState() extends State<_PullRequestRow> {
  bool _busy = false;

  void _open() {
    if (linkModifierHeld) {
      unawaited(openInBrowser(widget.state, widget.pr.url));
    } else {
      widget.onOpen();
    }
  }

  Future<void> _act(
    BridgePullRequestDetail detail,
    String action, {
    String? mergeMethod,
  }) async {
    if (_busy) return;
    if (mounted) setState(() => _busy = true);
    await runPullRequestActionFor(
      widget.state,
      widget.git.backend,
      detail,
      action,
      mergeMethod: mergeMethod,
      refresh: () async {
        if (mounted) setState(() => _busy = false);
        await widget.git.refreshPullRequest();
      },
    );
  }

  Future<void> _checkOut(String prompt) async {
    if (_busy) return;
    setState(() => _busy = true);
    final state = widget.state;
    await draftFromPullRequest(
      state,
      widget.git.backend,
      widget.pr.url,
      start: startOf(state.thread),
      fill: (draft) =>
          state.composerDrafts.merge(draftOfThread(draft.key), prompt),
    );
    if (mounted) setState(() => _busy = false);
  }

  Future<void> _confirmMerge(BridgePullRequestDetail detail) async {
    final method = mergeMethodPicks.of(detail);
    if (await confirmMerge(context, detail, method, widget.terms.singular)) {
      await _act(detail, 'merge', mergeMethod: method);
    }
  }

  _Trailing? _trailing(BridgePullRequestDetail detail) {
    final singular = widget.terms.singular;
    return switch (detail.action) {
      'resolve' => (
        label: 'Resolve',
        pending: 'Preparing…',
        tooltip:
            'Check the branch out and resolve the conflicts in a new thread',
        destructive: true,
        run: () => unawaited(_checkOut(detail.resolvePrompt)),
      ),
      'ready' => (
        label: 'Ready',
        pending: 'Marking…',
        tooltip: 'Mark this $singular as ready for review',
        destructive: false,
        run: () => unawaited(_act(detail, 'ready')),
      ),
      'fix' => (
        label: 'Fix',
        pending: 'Preparing…',
        tooltip: 'Fix the failing checks in a new thread',
        destructive: true,
        run: () => unawaited(_checkOut(detail.fixPrompt)),
      ),
      'merge' => (
        label: 'Merge…',
        pending: 'Merging…',
        tooltip: 'Merge this $singular (${detail.mergeMethod})',
        destructive: false,
        run: () => unawaited(_confirmMerge(detail)),
      ),
      _ => null,
    };
  }

  @override
  Widget build(BuildContext context) =>
      ValueListenableBuilder<BridgePullRequestDetail?>(
        valueListenable: widget.git.pullRequest,
        builder: (context, detail, _) => _row(context, detail),
      );

  Widget? _watching(String state) {
    final link = widget.watch;
    final listed = widget.state.thread.listed;
    if (link == null || listed == null || state != 'open') return null;
    return Semantics(
      button: true,
      label: 'Stop watching #${widget.pr.number}',
      child: Tooltip(
        message:
            'Watching: the agent wakes when checks finish, someone comments, '
            'or the branch conflicts. Click to stop.',
        child: InkWell(
          borderRadius: .circular(WsMetrics.radius),
          onTap: () => unawaited(
            widget.state.watchPullRequest(listed, link, watching: false),
          ),
          child: Icon(
            LucideIcons.eye,
            size: WsMetrics.iconSm,
            color: context.ws.textMuted,
          ),
        ),
      ),
    );
  }

  Widget _row(BuildContext context, BridgePullRequestDetail? detail) {
    final ws = context.ws;
    final pr = widget.pr;
    final presentation = pullRequestPresentation(
      detail?.state ?? pr.state,
      detail?.draft ?? pr.draft,
      ws,
    );
    final tooltip = detail == null
        ? '${capitalized(widget.terms.singular)} #${pr.number}'
        : _tooltip(detail, presentation.label);
    final trailing = detail == null ? null : _trailing(detail);
    final showChecks =
        detail != null &&
        detail.checksState != 'none' &&
        !detail.conflicting &&
        !detail.draft;
    final watching = _watching(detail?.state ?? pr.state);
    if (!showChecks && trailing == null) {
      return Tooltip(
        message: tooltip,
        child: CardRow(
          onTap: _open,
          children: [
            Icon(presentation.icon, size: 16, color: presentation.tone),
            Expanded(
              child: Text(
                '#${pr.number}: ${detail?.title ?? pr.title}',
                maxLines: 1,
                overflow: .ellipsis,
              ),
            ),
            ?watching,
          ],
        ),
      );
    }
    return Column(
      crossAxisAlignment: .stretch,
      children: [
        Tooltip(
          message: tooltip,
          child: InkWell(
            borderRadius: .circular(WsMetrics.radius),
            hoverColor: ws.hover,
            highlightColor: Colors.transparent,
            splashColor: Colors.transparent,
            onTap: _open,
            child: Padding(
              padding: const .fromLTRB(10, WsMetrics.space2, 10, 0),
              child: Row(
                crossAxisAlignment: .start,
                spacing: 10,
                children: [
                  Padding(
                    padding: const .only(top: 2),
                    child: Icon(
                      presentation.icon,
                      size: 16,
                      color: presentation.tone,
                    ),
                  ),
                  Expanded(
                    child: Text(
                      detail?.title ?? pr.title,
                      maxLines: 2,
                      overflow: .ellipsis,
                      style: compactStyle(ws.text, WsMetrics.fwMedium),
                    ),
                  ),
                ],
              ),
            ),
          ),
        ),
        Padding(
          padding: const .fromLTRB(36, 2, 10, WsMetrics.space2),
          child: Row(
            spacing: 4,
            children: [
              Text('#${pr.number}', style: smallStyle(ws.textMuted).tabular),
              if (detail case final detail? when showChecks)
                _ChecksBadge(state: widget.state, detail: detail),
              const Spacer(),
              ?watching,
              if (trailing case final action?)
                _TrailingButton(action: action, busy: _busy),
            ],
          ),
        ),
      ],
    );
  }
}

typedef _Trailing = ({
  String label,
  String pending,
  String tooltip,
  bool destructive,
  VoidCallback run,
});

class const _TrailingButton({
  required final _Trailing action,
  required final bool busy,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final tone = action.destructive ? ws.danger : ws.accent;
    return Tooltip(
      message: action.tooltip,
      child: InkWell(
        borderRadius: .circular(WsMetrics.radius),
        onTap: busy ? null : action.run,
        child: Padding(
          padding: const .symmetric(horizontal: WsMetrics.space2),
          child: Text(
            busy ? action.pending : action.label,
            style: smallStyle(busy ? ws.textFaint : tone, WsMetrics.fwMedium),
          ),
        ),
      ),
    );
  }
}

class const _ChecksBadge({
  required final SessionState state,
  required final BridgePullRequestDetail detail,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final checks = detail.checks;
    final incomplete = checks
        .where(
          (check) =>
              check.status == 'pending' || check.status == 'action-required',
        )
        .length;
    final failed = checks
        .where(
          (check) => check.status == 'failure' || check.status == 'cancelled',
        )
        .length;
    final count = incomplete > 0
        ? '${checks.length - incomplete}/${checks.length} checks'
        : failed > 0
        ? '$failed failed'
        : null;
    final (icon, tone) = rollupIcon(detail.checksState, ws);
    return MenuButton<void>(
      width: 360 + 2 * WsMetrics.space1,
      entries: (_) => [MenuWidget(_ChecksBody(state: state, detail: detail))],
      trigger: (open) => Semantics(
        button: true,
        label: 'Open checks: ${detail.checksSummary}',
        excludeSemantics: true,
        child: InkWell(
          borderRadius: .circular(WsMetrics.radius),
          onTap: open,
          child: Row(
            mainAxisSize: .min,
            spacing: 4,
            children: [
              Icon(icon, size: 14, color: tone),
              if (count case final count?)
                Text(count, style: smallStyle(ws.textMuted).tabular),
            ],
          ),
        ),
      ),
    );
  }
}

class const _ChecksBody({
  required final SessionState state,
  required final BridgePullRequestDetail detail,
}) extends StatefulWidget {
  @override
  State<_ChecksBody> createState() => _ChecksBodyState();
}

class _ChecksBodyState() extends State<_ChecksBody> {
  bool _showAll = false;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final detail = widget.detail;
    bool finished(BridgePullRequestCheck check) =>
        check.status == 'success' ||
        check.status == 'skipped' ||
        check.status == 'neutral';
    final unfinished = [
      for (final check in detail.checks)
        if (!finished(check)) check,
    ];
    final done = [
      for (final check in detail.checks)
        if (finished(check)) check,
    ];
    final collapsible = unfinished.isNotEmpty && done.isNotEmpty;
    return SizedBox(
      width: 360,
      child: Column(
        mainAxisSize: .min,
        crossAxisAlignment: .start,
        children: [
          Text(
            rollupLabel(detail.checksState),
            style: compactStyle(ws.text, WsMetrics.fwMedium),
          ),
          if (detail.checksSummary.isNotEmpty)
            Text(detail.checksSummary, style: smallStyle(ws.textMuted)),
          const SizedBox(height: WsMetrics.space2),
          for (final check in [
            ...unfinished,
            if (_showAll || !collapsible) ...done,
          ])
            PullRequestCheckRow(state: widget.state, check: check),
          if (collapsible)
            InkWell(
              borderRadius: .circular(WsMetrics.radius),
              onTap: () => setState(() => _showAll = !_showAll),
              child: Padding(
                padding: const .symmetric(vertical: WsMetrics.space2),
                child: Text(
                  _showAll ? 'Show less' : 'Show all',
                  style: smallStyle(ws.accent, WsMetrics.fwMedium),
                ),
              ),
            ),
        ],
      ),
    );
  }
}

String _tooltip(BridgePullRequestDetail detail, String stateLabel) => [
  '${detail.title} #${detail.number}',
  stateLabel,
  '${detail.base} ← ${detail.head}',
  if (detail.state == 'open' && detail.checksState != 'none')
    detail.checksSummary,
  if (detail.draft && detail.conflicting) 'Merge conflicts with ${detail.base}',
  '${detail.files} ${detail.files == 1 ? 'file' : 'files'} '
      '+${detail.added} −${detail.removed}',
].join('\n');
