import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../menu.dart';
import '../owned_subtree.dart';
import '../rust/api/git.dart';
import '../rust/third_party/meta_harness_core.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/text_figures.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'commit_dialog.dart';
import 'publish_dialog.dart';
import 'session_card_rows.dart';

class const GitActionsControl({super.key, required final SessionState state})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) => ValueListenableBuilder<GitState>(
    valueListenable: state.thread.git,
    builder: (context, git, _) => ListenableBuilder(
      listenable: .merge([git.status, git.running, git.result]),
      builder: (context, _) {
        if (git.running.value case final running?) {
          return _Progress(running: running);
        }
        if (!git.gitThread) return const SizedBox.shrink();
        if (git.result.value case final result?) {
          return _StatusRow(
            leading: Icon(
              LucideIcons.check,
              size: 14,
              color: context.ws.success,
            ),
            title: result.title,
            description: result.description,
          );
        }
        return _SplitRow(state: state, git: git);
      },
    ),
  );
}

class const _Progress({required final GitRunning running})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) => _StatusRow(
    leading: const SizedBox.square(
      dimension: 14,
      child: CircularProgressIndicator(strokeWidth: 1.5),
    ),
    title: running.label,
    description: running.output,
    tooltip: running.output,
    trailing: StreamBuilder<int>(
      stream: Stream.periodic(const Duration(seconds: 1), (tick) => tick),
      builder: (context, _) => Text(
        elapsed(DateTime.now().difference(running.since)),
        style: smallStyle(context.ws.textFaint).tabular,
      ),
    ),
  );
}

class const _StatusRow({
  required final Widget leading,
  required final String title,
  required final String? description,
  final String? tooltip,
  final Widget? trailing,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Padding(
      padding: const .symmetric(horizontal: 10, vertical: WsMetrics.space2),
      child: Row(
        spacing: 10,
        children: [
          leading,
          Expanded(
            child: Column(
              crossAxisAlignment: .start,
              children: [
                OneLine(title, compactStyle(ws.text, WsMetrics.fwMedium)),
                if (description case final description?)
                  if (tooltip case final tooltip?)
                    Tooltip(
                      message: tooltip,
                      child: OneLine(description, smallStyle(ws.textMuted)),
                    )
                  else
                    OneLine(description, smallStyle(ws.textMuted)),
              ],
            ),
          ),
          ?trailing,
        ],
      ),
    );
  }
}

class const _SplitRow({
  required final SessionState state,
  required final GitState git,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final status = git.status.value;
    if (status == null) return const SizedBox.shrink();
    final quick = git.quickAction();
    final action = quick.action;
    final VoidCallback? onPressed = switch (quick.kind) {
      .runAction =>
        action == null
            ? null
            : () => unawaited(_run(context, git, status, action)),
      .runPull => () => unawaited(git.pull(status)),
      .openPublish => () => unawaited(
        showPublishDialog(context, state, git.backend, status),
      ),
      .showHint => null,
    };
    final row = CardRow(
      onTap: onPressed,
      children: [
        Icon(_quickIcon(quick), size: 16, color: ws.textFaint),
        Flexible(child: OneLine(quick.label, null)),
      ],
    );
    final entries = _menu(context, state, git, status);
    return Row(
      children: [
        Expanded(
          child: onPressed == null
              ? DisabledAction(reason: quick.hint ?? quick.label, child: row)
              : row,
        ),
        SizedBox(
          width: 32,
          child: MenuButton<VoidCallback>(
            tooltip: 'Git action options',
            enabled: entries.isNotEmpty,
            onSelected: (run) => run(),
            entries: (choose) => [
              for (final entry in entries)
                MenuRow.custom(
                  child: _EntryLabel(entry),
                  disabledReason: entry.reason,
                  onTap: entry.reason == null ? () => choose(entry.run) : null,
                ),
              for (final notice in _notices(status))
                MenuWidget(
                  Padding(
                    padding: const .symmetric(horizontal: WsMetrics.space3),
                    child: WarningNotice(notice),
                  ),
                ),
            ],
            child: Center(
              child: Icon(
                LucideIcons.chevronDown,
                size: WsMetrics.iconMd,
                color: ws.textFaint,
              ),
            ),
          ),
        ),
      ],
    );
  }
}

class const _Entry(
  final String label,
  final IconData icon,
  final VoidCallback run, {
  final String? reason,
});

class const _EntryLabel(final _Entry entry) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Row(
    children: [
      SizedBox(width: 14, child: Icon(entry.icon, size: 14)),
      const SizedBox(width: WsMetrics.space3),
      Text(entry.label),
    ],
  );
}

List<_Entry> _menu(
  BuildContext context,
  SessionState state,
  GitState git,
  BridgeGitStatus status,
) {
  final terms = terminologyFor(status);
  return [
    for (final (item, reason) in git.menuItems())
      switch (item) {
        .commit => _Entry(
          'Commit',
          LucideIcons.gitCommit,
          () => unawaited(showCommitDialog(context, git, status)),
          reason: reason,
        ),
        .push => _Entry(
          'Push',
          LucideIcons.cloudUpload,
          () => unawaited(_run(context, git, status, .push)),
          reason: reason,
        ),
        .createPullRequest => _Entry(
          'Create ${terms.short}',
          LucideIcons.gitPullRequest,
          () => unawaited(_run(context, git, status, .createPullRequest)),
          reason: reason,
        ),
      },
    if (!status.remote)
      _Entry(
        'Publish repository…',
        LucideIcons.cloudUpload,
        () => unawaited(showPublishDialog(context, state, git.backend, status)),
      ),
  ];
}

class const GitStatusBuilder({
  super.key,
  required final SessionState state,
  required final Widget Function(GitState git) builder,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => ValueListenableBuilder<GitState>(
    valueListenable: state.thread.git,
    builder: (context, git, _) => ListenableBuilder(
      listenable: .merge([git.status, git.problem]),
      builder: (context, _) => builder(git),
    ),
  );
}

({bool offered, String? blocked}) gitInitOffer(
  SessionState state,
  GitState git,
) {
  final root = state.thread.session == null
      ? state.startRoot.value
      : state.thread.root;
  final status = git.status.value;
  final offered =
      root != null &&
      !state.isNoProjectRoot(root) &&
      git.problem.value == null &&
      status != null &&
      !status.repository;
  final String? blocked;
  if (git.running.value != null) {
    blocked = 'Initializing…';
  } else if (state.thread.status.value != RunStatus.idle) {
    blocked = 'Stop the current turn to initialize Git.';
  } else {
    blocked = null;
  }
  return (offered: offered, blocked: blocked);
}

List<String> _notices(BridgeGitStatus status) => [
  if (status.branch == null)
    'Detached HEAD: create and check out a branch to enable push and '
        '${terminologyFor(status).singular} actions.',
  if (status.branch != null &&
      status.changes.isEmpty &&
      status.behind > 0 &&
      status.ahead == 0)
    'Behind upstream. Pull/rebase first.',
];

IconData _quickIcon(QuickAction quick) => switch (quick.kind) {
  .runPull => LucideIcons.cloudDownload,
  .runAction => switch (quick.action) {
    .commit => LucideIcons.gitCommit,
    .push || .commitPush => LucideIcons.cloudUpload,
    _ => LucideIcons.gitPullRequest,
  },
  .openPublish => LucideIcons.cloudUpload,
  .showHint => LucideIcons.info,
};

Future<void> _run(
  BuildContext context,
  GitState git,
  BridgeGitStatus status,
  GitAction action,
) async {
  final branch = status.branch;
  final stacked = action == .commitPush || action == .commitPushPullRequest;
  if ((stacked && status.defaultBranch) ||
      ((stacked || action == .commit) && hasFolders(status.changes))) {
    await showCommitDialog(context, git, status, action: action);
    return;
  }
  if (branch == null || !status.defaultBranch || action == .commit) {
    await git.run(action, status);
    return;
  }
  final copy = defaultBranchCopy(
    action,
    branch,
    includesCommit: false,
    terms: terminologyFor(status),
  );
  final unavailable = featureBranchUnavailable(
    action,
    branch,
    changes: status.changes.isNotEmpty,
  );
  String? failure;
  await showOwnedDialog<void>(
    context: context,
    builder: (context) => StatefulBuilder(
      builder: (context, update) {
        Future<void> run(bool featureBranch) async {
          if (git.busy) return;
          final error = await git.run(
            action,
            status,
            featureBranch: featureBranch,
          );
          if (!context.mounted || ModalRoute.isCurrentOf(context) != true) {
            return;
          }
          if (error == null) {
            Navigator.of(context).pop();
          } else {
            update(() => failure = error);
          }
        }

        return ListenableBuilder(
          listenable: git.running,
          builder: (context, _) => ActionDialog(
            title: copy.title,
            dismiss: git.busy ? 'Hide' : 'Abort',
            actions: [
              PrimaryButton(
                label: 'Check out feature branch & continue',
                onPressed: unavailable == null && !git.busy
                    ? () => run(true)
                    : null,
                disabledReason: unavailable ?? 'Git action in progress.',
              ),
              SecondaryButton(
                label: copy.continueLabel,
                disabledReason: 'Git action in progress.',
                onPressed: git.busy ? null : () => run(false),
              ),
            ],
            children: [
              if (git.running.value case final running?) Text(running.label),
              Text(copy.description, style: DangerDialog.text(context)),
              if (unavailable case final reason?)
                Text(reason, style: DangerDialog.text(context)),
              if (failure case final error?) WarningNotice(error, danger: true),
            ],
          ),
        );
      },
    ),
  );
}
