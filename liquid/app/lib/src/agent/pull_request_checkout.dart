import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../menu.dart';
import '../rust/api/git.dart';
import '../session/backend.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import 'checkout_pull_request.dart';
import 'failures.dart';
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

class _PullRequestCheckOutState() extends State<PullRequestCheckOut> {
  bool _busy = false;
  late Future<BridgeGitStatus?> _shown;
  late PullRequestCheckOut _source;

  bool get _current =>
      mounted &&
      widget.git == _source.git &&
      widget.start == _source.start &&
      widget.url == _source.url;

  Future<void> _checkOut({required bool worktree}) async {
    final PullRequestCheckOut(:state, :git, :url, :start) = _source;
    if (_busy ||
        !_current ||
        (!worktree && refusedLocalCheckout(state, start))) {
      return;
    }
    setState(() => _busy = true);
    try {
      if (!worktree) {
        await checkCheckout(git, await _shown);
        if (!_current || refusedLocalCheckout(state, start)) return;
      }
      await draftFromPullRequest(
        state,
        git,
        url,
        start: start,
        worktree: worktree,
        fill: (_) {},
      );
    } on Object catch (error) {
      state.failed('Could not check out the pull request', error);
    } finally {
      if (mounted) setState(() => _busy = false);
    }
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
        onPressed: _busy || open == null
            ? () {}
            : () {
                _source = widget;
                _shown = localCheckoutStatus(widget.git);
                open();
              },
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
