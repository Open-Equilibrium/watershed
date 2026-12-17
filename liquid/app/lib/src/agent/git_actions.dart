import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../menu.dart';
import '../rust/api/git.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'commit_dialog.dart';
import 'publish_dialog.dart';
import 'session_card_rows.dart';

class GitActionsControl extends StatelessWidget {
  const GitActionsControl({super.key, required this.state});

  final SessionState state;

  @override
  Widget build(BuildContext context) => ValueListenableBuilder<GitState>(
    valueListenable: state.thread.git,
    builder: (context, git, _) => ListenableBuilder(
      listenable: Listenable.merge([git.status, git.running, git.result]),
      builder: (context, _) {
        if (git.running.value case final running?) {
          return _Progress(running: running);
        }
        if (!isGitThread(git)) return const SizedBox.shrink();
        if (git.result.value case final result?) {
          return _Result(result: result);
        }
        return _SplitRow(state: state, git: git);
      },
    ),
  );
}

class _Progress extends StatelessWidget {
  const _Progress({required this.running});

  final GitRunning running;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Padding(
      padding: const EdgeInsets.symmetric(
        horizontal: 10,
        vertical: WsMetrics.space2,
      ),
      child: Row(
        spacing: 10,
        children: [
          const SizedBox.square(
            dimension: 14,
            child: CircularProgressIndicator(strokeWidth: 1.5),
          ),
          Expanded(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(
                  running.label,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: TextStyle(
                    fontSize: WsMetrics.fsCompact,
                    fontWeight: WsMetrics.fwMedium,
                    color: ws.text,
                  ),
                ),
                if (running.output case final output?)
                  Tooltip(
                    message: output,
                    child: Text(
                      output,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: TextStyle(
                        color: ws.textMuted,
                        fontSize: WsMetrics.fsSmall,
                      ),
                    ),
                  ),
              ],
            ),
          ),
          StreamBuilder<int>(
            stream: Stream.periodic(const Duration(seconds: 1), (tick) => tick),
            builder: (context, _) => Text(
              elapsed(DateTime.now().difference(running.since)),
              style: TextStyle(
                color: ws.textFaint,
                fontSize: WsMetrics.fsSmall,
                fontFeatures: const [FontFeature.tabularFigures()],
              ),
            ),
          ),
        ],
      ),
    );
  }
}

class _Result extends StatelessWidget {
  const _Result({required this.result});

  final GitResult result;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Padding(
      padding: const EdgeInsets.symmetric(
        horizontal: 10,
        vertical: WsMetrics.space2,
      ),
      child: Row(
        spacing: 10,
        children: [
          Icon(LucideIcons.check, size: 14, color: ws.success),
          Expanded(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(
                  result.title,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: TextStyle(
                    fontSize: WsMetrics.fsCompact,
                    fontWeight: WsMetrics.fwMedium,
                    color: ws.text,
                  ),
                ),
                if (result.description case final description?)
                  Text(
                    description,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: TextStyle(
                      color: ws.textMuted,
                      fontSize: WsMetrics.fsSmall,
                    ),
                  ),
              ],
            ),
          ),
        ],
      ),
    );
  }
}

class _SplitRow extends StatelessWidget {
  const _SplitRow({required this.state, required this.git});

  final SessionState state;
  final GitState git;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final status = git.status.value;
    final quick = git.quickAction();
    final action = quick.action;
    final VoidCallback? onPressed = switch (quick.kind) {
      QuickKind.runAction =>
        action == null ? null : () => unawaited(_run(context, state, action)),
      QuickKind.runPull => () => unawaited(git.pull()),
      QuickKind.openPublish => () => unawaited(
        showPublishDialog(context, state),
      ),
      QuickKind.showHint => null,
    };
    final row = CardRow(
      onTap: onPressed,
      children: [
        Icon(_quickIcon(quick), size: 16, color: ws.textFaint),
        Flexible(
          child: Text(
            quick.label,
            maxLines: 1,
            overflow: TextOverflow.ellipsis,
          ),
        ),
      ],
    );
    final entries = status == null
        ? const <_Entry>[]
        : _menu(context, state, status);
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
              if (status != null)
                for (final notice in _notices(status))
                  MenuWidget(
                    Padding(
                      padding: const EdgeInsets.symmetric(
                        horizontal: WsMetrics.space3,
                      ),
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

class _Entry {
  const _Entry(this.label, this.icon, this.run, {this.reason});

  final String label;
  final IconData icon;
  final VoidCallback run;
  final String? reason;
}

class _EntryLabel extends StatelessWidget {
  const _EntryLabel(this.entry);

  final _Entry entry;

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
  BridgeGitStatus status,
) {
  final terms = terminologyFor(status);
  return [
    for (final (item, reason) in state.thread.git.value.menuItems())
      switch (item) {
        MenuItem.commit => _Entry(
          'Commit',
          LucideIcons.gitCommit,
          () => unawaited(showCommitDialog(context, state)),
          reason: reason,
        ),
        MenuItem.push => _Entry(
          'Push',
          LucideIcons.cloudUpload,
          () => unawaited(_run(context, state, BridgeGitAction.push)),
          reason: reason,
        ),
        MenuItem.createPullRequest => _Entry(
          'Create ${terms.short}',
          LucideIcons.gitPullRequest,
          () => unawaited(
            _run(context, state, BridgeGitAction.createPullRequest),
          ),
          reason: reason,
        ),
      },
    if (!status.remote)
      _Entry(
        'Publish repository…',
        LucideIcons.cloudUpload,
        () => unawaited(showPublishDialog(context, state)),
      ),
  ];
}

bool isGitThread(GitState git) =>
    git.problem.value == null && (git.status.value?.repository ?? false);

class GitStatusBuilder extends StatelessWidget {
  const GitStatusBuilder({
    super.key,
    required this.state,
    required this.builder,
  });

  final SessionState state;
  final Widget Function(GitState git) builder;

  @override
  Widget build(BuildContext context) => ValueListenableBuilder<GitState>(
    valueListenable: state.thread.git,
    builder: (context, git, _) => ListenableBuilder(
      listenable: Listenable.merge([git.status, git.problem]),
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
  QuickKind.runPull => LucideIcons.cloudDownload,
  QuickKind.runAction => switch (quick.action) {
    BridgeGitAction.commit => LucideIcons.gitCommit,
    BridgeGitAction.push ||
    BridgeGitAction.commitPush => LucideIcons.cloudUpload,
    _ => LucideIcons.gitPullRequest,
  },
  QuickKind.openPublish => LucideIcons.cloudUpload,
  QuickKind.showHint => LucideIcons.info,
};

Future<void> _run(
  BuildContext context,
  SessionState state,
  BridgeGitAction action,
) async {
  final git = state.thread.git.value;
  final status = git.status.value;
  final branch = status?.branch;
  if (status == null ||
      branch == null ||
      !status.defaultBranch ||
      action == BridgeGitAction.commit) {
    unawaited(git.run(action));
    return;
  }
  final includesCommit =
      (action == BridgeGitAction.commitPush ||
          action == BridgeGitAction.commitPushPullRequest) &&
      status.changes.isNotEmpty;
  final copy = defaultBranchCopy(
    action,
    branch,
    includesCommit: includesCommit,
    terms: terminologyFor(status),
  );
  final unavailable = featureBranchUnavailable(
    action,
    branch,
    changes: status.changes.isNotEmpty,
  );
  final featureBranch = await showDialog<bool>(
    context: context,
    builder: (context) => ActionDialog(
      title: copy.title,
      dismiss: 'Abort',
      actions: [
        PrimaryButton(
          label: 'Check out feature branch & continue',
          onPressed: unavailable == null
              ? () => Navigator.of(context).pop(true)
              : null,
          disabledReason: unavailable,
        ),
        SecondaryButton(
          label: copy.continueLabel,
          onPressed: () => Navigator.of(context).pop(false),
        ),
      ],
      children: [
        Text(copy.description, style: DangerDialog.text(context)),
        if (unavailable case final reason?)
          Text(reason, style: DangerDialog.text(context)),
      ],
    ),
  );
  if (featureBranch != null) {
    unawaited(git.run(action, featureBranch: featureBranch));
  }
}
