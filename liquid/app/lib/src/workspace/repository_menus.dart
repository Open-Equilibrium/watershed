import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../agent/checkout_pull_request.dart';
import '../agent/pull_request_actions.dart';
import '../agent/pull_request_prompts.dart';
import '../menu.dart';
import '../rust/api/git.dart';
import '../rust/api/source.dart';
import '../session/backend.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import 'repository_reads.dart';
import 'repository_rows.dart';

class RepositoryActions {
  RepositoryActions({
    required this.state,
    required this.reads,
    required this.repository,
    required this.environment,
  });

  final SessionState state;
  final RepositoryReads reads;
  final BridgeSourceRepository repository;
  final String? environment;

  List<MenuEntry> entries(
    BuildContext context,
    RepositoryRow row,
    ValueChanged<VoidCallback> choose,
  ) => switch (row) {
    PullRequestRow(:final summary) => [
      MenuRow(
        label: 'Checkout…',
        icon: LucideIcons.download,
        onTap: () => choose(() => unawaited(_checkOut(context, summary))),
      ),
      MenuRow(
        label: 'Ask a question',
        icon: LucideIcons.messagesSquare,
        onTap: () => choose(
          () => unawaited(
            _pullRequest(summary.number, (checkout, detail) async {
              askIn(
                state,
                askPullRequest(detail, pullRequestTerms(state, detail.url)),
              );
            }),
          ),
        ),
      ),
      MenuRow(
        label: 'Explain this PR',
        icon: LucideIcons.sparkles,
        onTap: () => choose(
          () => unawaited(
            _pullRequest(summary.number, (checkout, detail) async {
              askIn(
                state,
                explainPullRequest(detail, pullRequestTerms(state, detail.url)),
              );
            }),
          ),
        ),
      ),
      MenuRow(
        label: 'Fix findings',
        icon: LucideIcons.wrench,
        disabledReason: 'No failing checks or requested changes',
        onTap: !_hasFindings(summary)
            ? null
            : () => choose(
                () => unawaited(
                  _pullRequest(summary.number, (checkout, detail) async {
                    final git = checkout.git;
                    final threads = await git.pullRequestThreads(
                      summary.number,
                    );
                    final timeline = await git.pullRequestTimeline(
                      summary.number,
                    );
                    await fillOrCheckOut(
                      state,
                      git,
                      detail.url,
                      (inThisThread) => fixFindings(
                        detail,
                        pullRequestTerms(state, detail.url),
                        threads,
                        timeline,
                        inThisThread: inThisThread,
                      ),
                      project: (address: checkout.address, root: checkout.root),
                    );
                  }),
                ),
              ),
      ),
      const MenuDivider(),
      MenuRow(
        label: 'Copy link',
        icon: LucideIcons.link,
        onTap: () => choose(() => unawaited(_copy(summary.url, 'link'))),
      ),
      MenuRow(
        label: 'Copy PR number',
        icon: LucideIcons.copy,
        onTap: () =>
            choose(() => unawaited(_copy('#${summary.number}', 'number'))),
      ),
    ],
    IssueRow(:final summary) => [
      MenuRow(
        label: 'Start thread from this issue',
        icon: LucideIcons.messagesSquare,
        onTap: () => choose(() => unawaited(_startFromIssue(summary))),
      ),
      const MenuDivider(),
      MenuRow(
        label: 'Copy link',
        icon: LucideIcons.link,
        onTap: () => choose(() => unawaited(_copy(summary.url, 'link'))),
      ),
      MenuRow(
        label: 'Copy issue number',
        icon: LucideIcons.copy,
        onTap: () =>
            choose(() => unawaited(_copy(summary.displayKey, 'number'))),
      ),
    ],
    RemoteBranchRow(:final branch) => [
      MenuRow(
        label: 'Start thread on this branch',
        icon: LucideIcons.messagesSquare,
        onTap: () => choose(() => unawaited(_startOnBranch(branch))),
      ),
      const MenuDivider(),
      MenuRow(
        label: 'Copy branch name',
        icon: LucideIcons.copy,
        onTap: () => choose(() => unawaited(_copy(branch.name, 'branch'))),
      ),
    ],
  };

  static bool _hasFindings(BridgePullRequestSummary summary) =>
      summary.checksState == 'failing' ||
      summary.reviewDecision == 'changes-requested';

  Future<RepositoryCheckout> _checkout() async {
    final checkout = await reads.checkout(repository, environment);
    if (checkout == null) {
      throw StateError('No checkout of this repository here.');
    }
    return checkout;
  }

  Future<void> _guard(String what, Future<void> Function() action) async {
    try {
      await action();
    } on Object catch (error) {
      state.notify(NoticeLevel.error, 'Could not $what. $error');
    }
  }

  Future<void> _pullRequest(
    int number,
    Future<void> Function(
      RepositoryCheckout checkout,
      BridgePullRequestDetail detail,
    )
    run,
  ) => _guard('read the pull request', () async {
    final checkout = await _checkout();
    await run(checkout, await checkout.git.pullRequest(number));
  });

  Future<void> _checkOut(BuildContext context, BridgePullRequestSummary pr) =>
      _guard('check out the pull request', () async {
        final checkout = await _checkout();
        if (!context.mounted) return;
        await showCheckoutPullRequestDialog(
          context,
          state,
          null,
          git: checkout.git,
          start: (address: reads.addressOf(environment), root: checkout.root),
          reference: pr.url,
        );
      });

  Future<void> _startFromIssue(BridgeIssueSummary issue) =>
      _guard('start the thread', () async {
        final checkout = await _checkout();
        state.revealThread?.call();
        state.newSession(
          start: (address: reads.addressOf(environment), root: checkout.root),
        );
        await state.thread.pickIssue(issue);
      });

  Future<void> _startOnBranch(BridgeRemoteBranch branch) =>
      _guard('start the thread', () async {
        final checkout = await _checkout();
        state.revealThread?.call();
        state.newSession(
          start: (address: reads.addressOf(environment), root: checkout.root),
        );
        state.thread.newWorktree.value = true;
        state.thread.base.value = '${branch.remote}/${branch.name}';
      });

  Future<void> _copy(String text, String what) => _guard(
    'copy the $what',
    () => Clipboard.setData(ClipboardData(text: text)),
  );
}
