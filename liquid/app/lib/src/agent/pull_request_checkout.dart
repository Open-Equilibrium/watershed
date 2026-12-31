import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../menu.dart';
import '../session/backend.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../waits.dart';
import 'checkout_pull_request.dart';
import 'pull_request_prompts.dart';

class const PullRequestCheckOut({
  super.key,
  required final SessionState state,
  required final GitBackend git,
  required final String url,
  required final StartPlace start,
}) extends StatefulWidget {
  @override
  State<PullRequestCheckOut> createState() => _PullRequestCheckOutState();
}

class _PullRequestCheckOutState()
    extends State<PullRequestCheckOut>
    with Waits {
  Future<void> _checkOut({required bool worktree}) async {
    final PullRequestCheckOut(:state, :git, :url, :start) = widget;
    if (waiting || (!worktree && refusedWhileRunning(state, state.thread))) {
      return;
    }
    await waitFor(
      () => draftFromPullRequest(
        state,
        git,
        url,
        start: start,
        worktree: worktree,
        fill: (_) {},
      ),
    );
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
        label: waiting ? 'Checking out...' : 'Check out',
        onPressed: waiting ? () {} : open,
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
