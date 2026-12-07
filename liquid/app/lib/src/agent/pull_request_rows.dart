import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../controls.dart';
import '../menu.dart';
import '../rust/api/git.dart';
import '../session/session_state.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'pull_request_checks.dart';
import 'session_card_rows.dart';
import 'session_menus.dart';

Future<bool> confirmMerge(
  BuildContext context,
  BridgePullRequestDetail detail,
  String singular,
) async {
  final merge = await showDialog<bool>(
    context: context,
    builder: (context) => ActionDialog(
      title: 'Merge $singular?',
      actions: [
        PrimaryButton(
          label: 'Merge',
          onPressed: () => Navigator.of(context).pop(true),
        ),
      ],
      children: [
        Text(
          'This merges #${detail.number} using ${detail.mergeMethod}.',
          style: DangerDialog.text(context),
        ),
      ],
    ),
  );
  return merge == true;
}

class PullRequestRows extends StatelessWidget {
  const PullRequestRows({super.key, required this.state, required this.onOpen});

  final SessionState state;
  final VoidCallback onOpen;

  @override
  Widget build(BuildContext context) => ValueListenableBuilder<GitState>(
    valueListenable: state.git,
    builder: (context, git, _) => ValueListenableBuilder<BridgeGitStatus?>(
      valueListenable: git.status,
      builder: (context, status, _) {
        final pr = status?.pullRequest;
        if (status == null || pr == null) return const SizedBox.shrink();
        return _PullRequestRow(
          key: ValueKey((git, pr.number)),
          state: state,
          git: git,
          terms: terminologyFor(status),
          pr: pr,
          onOpen: onOpen,
        );
      },
    ),
  );
}

class _PullRequestRow extends StatefulWidget {
  const _PullRequestRow({
    super.key,
    required this.state,
    required this.git,
    required this.terms,
    required this.pr,
    required this.onOpen,
  });

  final SessionState state;
  final GitState git;
  final Terminology terms;
  final BridgeBranchPullRequest pr;
  final VoidCallback onOpen;

  @override
  State<_PullRequestRow> createState() => _PullRequestRowState();
}

class _PullRequestRowState extends State<_PullRequestRow> {
  bool _busy = false;

  void _open() {
    final keys = HardwareKeyboard.instance;
    if (keys.isMetaPressed ||
        keys.isControlPressed ||
        keys.isShiftPressed ||
        keys.isAltPressed) {
      unawaited(openInBrowser(widget.state, widget.pr.url));
    } else {
      widget.onOpen();
    }
  }

  Future<void> _act(String action, {String? mergeMethod}) async {
    if (_busy) return;
    setState(() => _busy = true);
    try {
      await widget.git.backend.runPullRequestAction(
        widget.pr.number,
        action,
        mergeMethod: mergeMethod,
      );
      widget.state.notify(
        NoticeLevel.info,
        action == 'ready' ? 'Marked ready for review' : 'Merge requested',
      );
    } on Object catch (error) {
      widget.state.notify(
        NoticeLevel.error,
        action == 'ready'
            ? 'Could not mark this ready for review. $error'
            : 'Could not merge this ${widget.terms.singular}. $error',
      );
    }
    if (!mounted) return;
    setState(() => _busy = false);
    await widget.git.readPullRequest();
  }

  Future<void> _checkOut(String prompt) async {
    if (_busy) return;
    setState(() => _busy = true);
    try {
      final checked = await widget.git.backend.pullRequestWorktree(
        widget.pr.url,
      );
      await widget.state.draftFor(checked);
      widget.state.draft.value = prompt;
    } on Object catch (error) {
      widget.state.notify(
        NoticeLevel.error,
        'Could not prepare the pull request checkout. $error',
      );
    }
    if (mounted) setState(() => _busy = false);
  }

  Future<void> _confirmMerge(BridgePullRequestDetail detail) async {
    if (await confirmMerge(context, detail, widget.terms.singular) && mounted) {
      await _act('merge', mergeMethod: detail.mergeMethod);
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
        run: () => unawaited(_act('ready')),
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

  Widget _row(BuildContext context, BridgePullRequestDetail? detail) {
    final ws = context.ws;
    final pr = widget.pr;
    final presentation = pullRequestPresentation(
      detail?.state ?? pr.state,
      detail?.draft ?? pr.draft,
      ws,
    );
    final tooltip = detail == null
        ? '${_capital(widget.terms.singular)} #${pr.number}'
        : _tooltip(detail, presentation.label);
    final trailing = detail == null ? null : _trailing(detail);
    final showChecks =
        detail != null &&
        detail.checksState != 'none' &&
        !detail.conflicting &&
        !detail.draft;
    if (!showChecks && trailing == null) {
      return Tooltip(
        message: tooltip,
        child: CardRow(
          onTap: _open,
          children: [
            Icon(presentation.icon, size: 16, color: presentation.tone),
            Flexible(
              child: Text(
                '#${pr.number}: ${detail?.title ?? pr.title}',
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
              ),
            ),
          ],
        ),
      );
    }
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Tooltip(
          message: tooltip,
          child: InkWell(
            borderRadius: BorderRadius.circular(WsMetrics.radiusLg),
            hoverColor: ws.hover,
            highlightColor: Colors.transparent,
            splashColor: Colors.transparent,
            onTap: _open,
            child: Padding(
              padding: const EdgeInsets.fromLTRB(10, WsMetrics.space2, 10, 0),
              child: Row(
                crossAxisAlignment: CrossAxisAlignment.start,
                spacing: 10,
                children: [
                  Padding(
                    padding: const EdgeInsets.only(top: 2),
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
                      overflow: TextOverflow.ellipsis,
                      style: TextStyle(
                        fontSize: WsMetrics.fsCompact,
                        fontWeight: WsMetrics.fwMedium,
                        color: ws.text,
                      ),
                    ),
                  ),
                ],
              ),
            ),
          ),
        ),
        Padding(
          padding: const EdgeInsets.fromLTRB(36, 2, 10, WsMetrics.space2),
          child: Row(
            spacing: 4,
            children: [
              Text(
                '#${pr.number}',
                style: TextStyle(
                  fontSize: WsMetrics.fsSmall,
                  color: ws.textMuted,
                  fontFeatures: const [FontFeature.tabularFigures()],
                ),
              ),
              if (detail case final detail? when showChecks)
                _ChecksBadge(state: widget.state, detail: detail),
              const Spacer(),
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

class _TrailingButton extends StatelessWidget {
  const _TrailingButton({required this.action, required this.busy});

  final _Trailing action;
  final bool busy;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final tone = action.destructive ? ws.danger : ws.accent;
    return Tooltip(
      message: action.tooltip,
      child: InkWell(
        borderRadius: BorderRadius.circular(WsMetrics.radiusSm),
        onTap: busy ? null : action.run,
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space2),
          child: Text(
            busy ? action.pending : action.label,
            style: TextStyle(
              fontSize: WsMetrics.fsSmall,
              fontWeight: WsMetrics.fwMedium,
              color: busy ? ws.textFaint : tone,
            ),
          ),
        ),
      ),
    );
  }
}

class _ChecksBadge extends StatelessWidget {
  const _ChecksBadge({required this.state, required this.detail});

  final SessionState state;
  final BridgePullRequestDetail detail;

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
          borderRadius: BorderRadius.circular(WsMetrics.radiusSm),
          onTap: open,
          child: Row(
            mainAxisSize: MainAxisSize.min,
            spacing: 4,
            children: [
              Icon(icon, size: 14, color: tone),
              if (count case final count?)
                Text(
                  count,
                  style: TextStyle(
                    fontSize: WsMetrics.fsSmall,
                    color: ws.textMuted,
                    fontFeatures: const [FontFeature.tabularFigures()],
                  ),
                ),
            ],
          ),
        ),
      ),
    );
  }
}

class _ChecksBody extends StatefulWidget {
  const _ChecksBody({required this.state, required this.detail});

  final SessionState state;
  final BridgePullRequestDetail detail;

  @override
  State<_ChecksBody> createState() => _ChecksBodyState();
}

class _ChecksBodyState extends State<_ChecksBody> {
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
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text(
            rollupLabel(detail.checksState),
            style: TextStyle(
              fontSize: WsMetrics.fsCompact,
              fontWeight: WsMetrics.fwMedium,
              color: ws.text,
            ),
          ),
          if (detail.checksSummary.isNotEmpty)
            Text(
              detail.checksSummary,
              style: TextStyle(
                fontSize: WsMetrics.fsSmall,
                color: ws.textMuted,
              ),
            ),
          const SizedBox(height: WsMetrics.space2),
          for (final check in [
            ...unfinished,
            if (_showAll || !collapsible) ...done,
          ])
            PullRequestCheckRow(state: widget.state, check: check),
          if (collapsible)
            InkWell(
              borderRadius: BorderRadius.circular(WsMetrics.radiusSm),
              onTap: () => setState(() => _showAll = !_showAll),
              child: Padding(
                padding: const EdgeInsets.symmetric(vertical: WsMetrics.space2),
                child: Text(
                  _showAll ? 'Show less' : 'Show all',
                  style: TextStyle(
                    fontSize: WsMetrics.fsSmall,
                    fontWeight: WsMetrics.fwMedium,
                    color: ws.accent,
                  ),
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

String _capital(String text) => '${text[0].toUpperCase()}${text.substring(1)}';
