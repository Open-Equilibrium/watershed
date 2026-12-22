import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../menu.dart';
import '../session/backend.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import 'checkout_pull_request.dart';
import 'pull_request_prompts.dart';

class PullRequestCheckOut extends StatefulWidget {
  const PullRequestCheckOut({
    super.key,
    required this.state,
    required this.git,
    required this.url,
    required this.start,
  });

  final SessionState state;
  final GitBackend git;
  final String url;
  final StartPlace start;

  @override
  State<PullRequestCheckOut> createState() => _PullRequestCheckOutState();
}

class _PullRequestCheckOutState extends State<PullRequestCheckOut> {
  bool _busy = false;

  Future<void> _checkOut({required bool worktree}) async {
    final PullRequestCheckOut(:state, :git, :url, :start) = widget;
    if (_busy || (!worktree && refusedWhileRunning(state, state.thread))) {
      return;
    }
    setState(() => _busy = true);
    await draftFromPullRequest(
      state,
      git,
      url,
      start: start,
      worktree: worktree,
      fill: (_) {},
    );
    if (mounted) setState(() => _busy = false);
  }

  @override
  Widget build(BuildContext context) => MenuButton<bool>(
    key: const Key('check out'),
    width: 340,
    onSelected: (worktree) => unawaited(_checkOut(worktree: worktree)),
    trigger: (open) => Tooltip(
      message: 'Check out this pull request',
      child: SecondaryButton(
        icon: LucideIcons.gitBranch,
        label: _busy ? 'Checking out...' : 'Check out',
        onPressed: _busy ? () {} : open,
      ),
    ),
    entries: (choose) => [
      MenuRow(
        label: 'In a separate worktree',
        description: 'Its own folder and thread. Nothing you have open moves.',
        icon: LucideIcons.gitBranchPlus,
        wrap: true,
        onTap: () => choose(true),
      ),
      MenuRow(
        label: 'In this repository',
        description: 'Switches the branch you are working in.',
        icon: LucideIcons.gitBranch,
        wrap: true,
        onTap: () => choose(false),
      ),
    ],
  );
}
