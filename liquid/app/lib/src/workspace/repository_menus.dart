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
  final RepositoryCheckout? known,
}) {
  List<MenuEntry> entries(
    BuildContext context,
    RepositoryRow row,
    ValueChanged<VoidCallback> choose,
  ) {
    MenuRow act(
      String label,
      IconData icon,
      Future<void> Function() run, {
      String? off,
    }) => MenuRow(
      label: label,
      icon: icon,
      disabledReason: off,
      onTap: off == null ? () => choose(() => unawaited(run())) : null,
    );
    MenuRow copy(String label, String text, [IconData? icon]) => act(
      'Copy $label',
      icon ?? LucideIcons.copy,
      () => _copy(text, label.split(' ').last),
    );
    final browse = act(
      'Open in browser',
      LucideIcons.externalLink,
      () => openInBrowser(state, row.url),
    );
    return switch (row) {
      PullRequestRow(:final summary) => [
        browse,
        act('Checkout…', LucideIcons.download, () => _checkOut(context, row)),
        act(
          'Ask a question',
          LucideIcons.messagesSquare,
          () => _ask(row, askPullRequest),
        ),
        act(
          'Explain this PR',
          LucideIcons.sparkles,
          () => _ask(row, explainPullRequest),
        ),
        act(
          'Fix findings',
          LucideIcons.wrench,
          () => _fix(row),
          off: _hasFindings(summary)
              ? null
              : 'No failing checks or requested changes',
        ),
        const MenuDivider(),
        copy('link', row.url, LucideIcons.link),
        copy('pull request number', '#${summary.number}'),
      ],
      IssueRow(:final summary) => [
        browse,
        if (!scope.several)
          act(
            'Start thread from this issue',
            LucideIcons.messagesSquare,
            () => _start(row, () => state.thread.pickIssue(summary)),
          ),
        const MenuDivider(),
        copy('link', row.url, LucideIcons.link),
        copy('issue number', summary.displayKey),
      ],
      RemoteBranchRow(:final branch) => [
        act(
          'Start thread on this branch',
          LucideIcons.messagesSquare,
          () => _start(row, () {
            state.thread.newWorktree.value = true;
            state.thread.base.value = '${branch.remote}/${branch.name}';
          }),
        ),
        const MenuDivider(),
        copy('branch name', branch.name),
      ],
    };
  }

  static bool _hasFindings(PullRequestSummary summary) =>
      summary.checksState == 'failing' ||
      summary.reviewDecision == 'changes-requested';

  Future<RepositoryCheckout> _checkout(RepositoryRow row) async {
    if (scope.unopenable(row) case final problem?) throw StateError(problem);
    final checkout = await scope.opening(row, known)();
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
    PullRequestRow row,
    Future<void> Function(
      RepositoryCheckout checkout,
      BridgePullRequestDetail detail,
      ThreadSession from,
    )
    run,
  ) => _guard('read the pull request', () async {
    final from = state.thread;
    final checkout = await _checkout(row);
    final detail = await checkout.git.pullRequest(row.summary.number);
    await run(checkout, detail, from);
  });

  Future<void> _ask(
    PullRequestRow row,
    ComposerFill Function(BridgePullRequestDetail, Terminology) prompt,
  ) => _pullRequest(row, (checkout, detail, from) async {
    final terms = pullRequestTerms(state, detail.url);
    askIn(state, prompt(detail, terms), from: from);
  });

  Future<void> _fix(PullRequestRow row) =>
      _pullRequest(row, (checkout, detail, from) async {
        final git = checkout.git;
        final threads = await git.pullRequestThreads(detail.number);
        final activity = await git.pullRequestActivity(detail.number);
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
      });

  Future<void> _checkOut(BuildContext context, PullRequestRow row) =>
      _guard('check out the pull request', () async {
        final checkout = await _checkout(row);
        if (!context.mounted) return;
        await showCheckoutPullRequestDialog(
          context,
          state,
          null,
          git: checkout.git,
          start: placeOf(checkout),
          reference: row.url,
        );
      });

  Future<void> _start(RepositoryRow row, FutureOr<void> Function() fill) =>
      _guard('start the thread', () async {
        startSession(state, placeOf(await _checkout(row)));
        await fill();
      });

  Future<void> _copy(String text, String what) => _guard(
    'copy the $what',
    () => Clipboard.setData(ClipboardData(text: text)),
  );
}
