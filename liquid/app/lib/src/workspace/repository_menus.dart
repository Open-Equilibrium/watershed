import '../rust/third_party/meta_harness_core.dart';

import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../agent/checkout_pull_request.dart';
import '../agent/pull_request_actions.dart';
import '../agent/pull_request_prompts.dart';
import '../agent/session_menus.dart' show openInBrowser;
import '../menu.dart';
import '../rust/api/git.dart';
import '../session/backend.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import 'list_place.dart';
import 'repository_reads.dart' show placeOf;
import 'repository_rows.dart';

class RepositoryActions({
  required final SessionState state,
  required final ListScope scope,
}) {
  List<MenuEntry> entries(
    BuildContext context,
    RepositoryRow row,
    ValueChanged<VoidCallback> choose,
  ) => switch (row) {
    PullRequestRow(:final summary) => [
      _browse(row, choose),
      MenuRow(
        label: 'Checkout…',
        icon: LucideIcons.download,
        onTap: () => choose(() => unawaited(_checkOut(context, row, summary))),
      ),
      MenuRow(
        label: 'Ask a question',
        icon: LucideIcons.messagesSquare,
        onTap: () => choose(
          () => unawaited(
            _pullRequest(row, summary.number, (checkout, detail, from) async {
              askIn(
                state,
                askPullRequest(detail, pullRequestTerms(state, detail.url)),
                from: from,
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
            _pullRequest(row, summary.number, (checkout, detail, from) async {
              askIn(
                state,
                explainPullRequest(detail, pullRequestTerms(state, detail.url)),
                from: from,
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
                  _pullRequest(row, summary.number, (
                    checkout,
                    detail,
                    from,
                  ) async {
                    final git = checkout.git;
                    final threads = await git.pullRequestThreads(
                      summary.number,
                    );
                    final activity = await git.pullRequestActivity(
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
                        activity.events,
                        inThisThread: inThisThread,
                      ),
                      project: placeOf(checkout),
                      from: from,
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
        label: 'Copy pull request number',
        icon: LucideIcons.copy,
        onTap: () =>
            choose(() => unawaited(_copy('#${summary.number}', 'number'))),
      ),
    ],
    IssueRow(:final summary) => [
      _browse(row, choose),
      if (!scope.several)
        MenuRow(
          label: 'Start thread from this issue',
          icon: LucideIcons.messagesSquare,
          onTap: () => choose(() => unawaited(_startFromIssue(row, summary))),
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
        onTap: () => choose(() => unawaited(_startOnBranch(row, branch))),
      ),
      const MenuDivider(),
      MenuRow(
        label: 'Copy branch name',
        icon: LucideIcons.copy,
        onTap: () => choose(() => unawaited(_copy(branch.name, 'branch'))),
      ),
    ],
  };

  MenuRow _browse(RepositoryRow row, ValueChanged<VoidCallback> choose) =>
      MenuRow(
        label: 'Open in browser',
        icon: LucideIcons.externalLink,
        onTap: () => choose(() => unawaited(openInBrowser(state, row.url))),
      );

  static bool _hasFindings(PullRequestSummary summary) =>
      summary.checksState == 'failing' ||
      summary.reviewDecision == 'changes-requested';

  Future<RepositoryCheckout> _checkout(RepositoryRow row) async {
    if (scope.unopenable(row) case final problem?) throw StateError(problem);
    final checkout = await scope.opening(row, null)();
    if (checkout == null) {
      throw StateError('No checkout of this repository here.');
    }
    return checkout;
  }

  Future<void> _guard(String what, Future<void> Function() action) async {
    try {
      await action();
    } on Object catch (error) {
      state.notify(.error, 'Could not $what. $error');
    }
  }

  Future<void> _pullRequest(
    RepositoryRow row,
    int number,
    Future<void> Function(
      RepositoryCheckout checkout,
      BridgePullRequestDetail detail,
      ThreadSession from,
    )
    run,
  ) => _guard('read the pull request', () async {
    final from = state.thread;
    final checkout = await _checkout(row);
    await run(checkout, await checkout.git.pullRequest(number), from);
  });

  Future<void> _checkOut(
    BuildContext context,
    RepositoryRow row,
    PullRequestSummary pr,
  ) => _guard('check out the pull request', () async {
    final checkout = await _checkout(row);
    if (!context.mounted) return;
    await showCheckoutPullRequestDialog(
      context,
      state,
      null,
      git: checkout.git,
      start: placeOf(checkout),
      reference: pr.url,
    );
  });

  Future<void> _startFromIssue(RepositoryRow row, IssueSummary issue) =>
      _guard('start the thread', () async {
        final checkout = await _checkout(row);
        startSession(state, placeOf(checkout));
        await state.thread.pickIssue(issue);
      });

  Future<void> _startOnBranch(RepositoryRow row, BridgeRemoteBranch branch) =>
      _guard('start the thread', () async {
        final checkout = await _checkout(row);
        startSession(state, placeOf(checkout));
        state.thread.newWorktree.value = true;
        state.thread.base.value = '${branch.remote}/${branch.name}';
      });

  Future<void> _copy(String text, String what) => _guard(
    'copy the $what',
    () => Clipboard.setData(ClipboardData(text: text)),
  );
}
