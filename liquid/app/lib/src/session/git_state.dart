import 'dart:async';

import 'package:flutter/foundation.dart';

import '../rust/api/git.dart';
import '../rust/api/session.dart';
import 'backend.dart';

typedef Terminology = ({String singular, String short});

Terminology terminologyFor(BridgeGitStatus? status) =>
    status?.provider?.toLowerCase() == 'gitlab'
    ? (singular: 'merge request', short: 'MR')
    : (singular: 'pull request', short: 'PR');

enum QuickKind { runAction, runPull, openPublish, showHint }

@immutable
class QuickAction {
  const QuickAction(this.label, this.kind) : action = null, hint = null;

  const QuickAction.run(this.label, BridgeGitAction this.action)
    : kind = QuickKind.runAction,
      hint = null;

  const QuickAction.hint(String this.hint, [this.label = 'Commit'])
    : kind = QuickKind.showHint,
      action = null;

  final String label;
  final QuickKind kind;
  final BridgeGitAction? action;
  final String? hint;
}

enum MenuItem { commit, push, createPullRequest }

typedef GitResult = ({String title, String? description});

typedef PendingLineComment = ({
  String path,
  BridgeReviewComment shown,
  BridgeLineComment sent,
});

typedef GitRunning = ({String label, String? output, DateTime since});

class _PullRequestDetail extends ValueNotifier<BridgePullRequestDetail?> {
  _PullRequestDetail({required this.onWatched, required this.onUnwatched})
    : super(null);

  final VoidCallback onWatched;
  final VoidCallback onUnwatched;

  bool get watched => hasListeners;

  @override
  void addListener(VoidCallback listener) {
    final first = !hasListeners;
    super.addListener(listener);
    if (first) onWatched();
  }

  @override
  void removeListener(VoidCallback listener) {
    super.removeListener(listener);
    if (!hasListeners) onUnwatched();
  }
}

Future<bool> inGitRepository(GitState git) async {
  if (git.status.value != null || git.problem.value != null) {
    return git.gitThread;
  }
  try {
    return (await git.backend.status()).repository;
  } on Object {
    return false;
  }
}

Future<String?> defaultRef(GitBackend git) async => (await git.refs(
  '',
  limit: 200,
)).refs.where((ref) => ref.default_).firstOrNull?.name;

Duration pullRequestInterval(List<BridgePullRequestCheck> checks) => Duration(
  seconds:
      checks.isEmpty ||
          checks.any(
            (check) =>
                check.status == 'pending' || check.status == 'action-required',
          )
      ? 45
      : 60,
);

class GitState {
  GitState(this._git, {required this.onError}) {
    _watch = _git.watch().listen((next) {
      status.value = next;
      _follow(next.pullRequest);
    }, onError: (Object error) => problem.value = 'Git status is unavailable.');
  }

  final GitBackend _git;

  final void Function(String title, String message) onError;
  late final StreamSubscription<BridgeGitStatus> _watch;

  final status = ValueNotifier<BridgeGitStatus?>(null);
  final problem = ValueNotifier<String?>(null);
  final running = ValueNotifier<GitRunning?>(null);
  final result = ValueNotifier<GitResult?>(null);
  late final pullRequest = _PullRequestDetail(
    onWatched: () => unawaited(readPullRequest()),
    onUnwatched: () {
      _pullTimer?.cancel();
      _pullAttempt++;
    },
  );
  Timer? _resultTimer;
  Timer? _pullTimer;
  int _pullAttempt = 0;
  BridgeBranchPullRequest? _followed;

  void _follow(BridgeBranchPullRequest? pr) {
    final followed = _followed;
    if (pr?.number == followed?.number &&
        pr?.state == followed?.state &&
        pr?.draft == followed?.draft) {
      return;
    }
    _followed = pr;
    _pullAttempt++;
    _pullTimer?.cancel();
    pullRequest.value = null;
    if (pr != null && pullRequest.watched) {
      unawaited(readPullRequest());
    }
  }

  Future<void> readPullRequest() async {
    final number = _followed?.number;
    if (number == null) return;
    _pullTimer?.cancel();
    final attempt = ++_pullAttempt;
    try {
      final detail = await _git.pullRequest(number);
      if (attempt == _pullAttempt) pullRequest.value = detail;
    } on Object catch (_) {}
    if (attempt == _pullAttempt) _schedulePullRequest();
  }

  void _schedulePullRequest() {
    _pullTimer?.cancel();
    if (_followed?.state != 'open') return;
    _pullTimer = Timer(
      pullRequestInterval(pullRequest.value?.checks ?? const []),
      () => unawaited(readPullRequest()),
    );
  }

  bool get busy => running.value != null;

  bool get gitThread =>
      problem.value == null && (status.value?.repository ?? false);

  GitBackend get backend => _git;

  QuickAction quickAction() => resolveQuickAction(status.value, busy: busy);

  List<(MenuItem, String?)> menuItems() =>
      buildMenuItems(status.value, busy: busy);

  Future<void> run(
    BridgeGitAction action, {
    String? message,
    List<String>? files,
    bool featureBranch = false,
  }) async {
    if (busy) return;
    _showResult(null);
    await _whileBusy(
      'Starting source control action…',
      'Action failed',
      () async {
        await for (final step in _git.run(
          action,
          message: message,
          files: files,
          featureBranch: featureBranch,
        )) {
          switch (step.kind) {
            case BridgeGitProgressKind.phase:
              _progress(step.text);
            case BridgeGitProgressKind.hook:
              _progress('Running ${step.text}…');
            case BridgeGitProgressKind.output:
              _progress(running.value!.label, step.text);
            case BridgeGitProgressKind.finished:
              _showResult((title: step.text, description: step.description));
            case BridgeGitProgressKind.failed:
              onError('Action failed', step.text);
          }
        }
      },
    );
  }

  Future<void> pull() =>
      _whileBusy('Pulling latest changes…', 'Pull failed', () async {
        final (title, description) = await _git.pull();
        _showResult((title: title, description: description));
      });

  Future<void> initialize() =>
      _whileBusy('Initializing…', 'Git initialization failed', _git.init);

  void _progress(String label, [String? output]) => running.value = (
    label: label,
    output: output,
    since: running.value?.since ?? DateTime.now(),
  );

  Future<void> _whileBusy(
    String label,
    String failure,
    Future<void> Function() action,
  ) async {
    if (busy) return;
    _progress(label);
    try {
      await action();
    } on Object catch (error) {
      onError(failure, '$error');
    } finally {
      running.value = null;
    }
  }

  void _showResult(GitResult? next) {
    _resultTimer?.cancel();
    result.value = next;
    if (next != null) {
      _resultTimer = Timer(
        const Duration(seconds: 10),
        () => result.value = null,
      );
    }
  }

  void dispose() {
    _resultTimer?.cancel();
    _pullTimer?.cancel();
    _followed = null;
    unawaited(_watch.cancel());
    _git.close();
  }
}

QuickAction resolveQuickAction(BridgeGitStatus? status, {required bool busy}) {
  if (busy) return const QuickAction.hint('Git action in progress.');
  if (status == null) {
    return const QuickAction.hint('Git status is unavailable.');
  }
  final terms = terminologyFor(status);
  final openPr = status.pullRequest?.state == 'open';
  final ahead = status.ahead > 0;
  final behind = status.behind > 0;
  final defaultRef = status.defaultBranch;
  const upToDate = QuickAction.hint('Branch is up to date. No action needed.');
  QuickAction pushOrCreate() => openPr || defaultRef
      ? QuickAction.run(
          'Push',
          defaultRef ? BridgeGitAction.commitPush : BridgeGitAction.push,
        )
      : QuickAction.run(
          'Push & create ${terms.short}',
          BridgeGitAction.createPullRequest,
        );
  if (status.branch == null) {
    return QuickAction.hint(
      'Create and checkout a ref before pushing or opening a ${terms.singular}.',
    );
  }
  if (status.changes.isNotEmpty) {
    if (behind || (!status.upstream && !status.remote)) {
      return const QuickAction.run('Commit', BridgeGitAction.commit);
    }
    return openPr || defaultRef
        ? const QuickAction.run('Commit & push', BridgeGitAction.commitPush)
        : QuickAction.run(
            'Commit, push & ${terms.short}',
            BridgeGitAction.commitPushPullRequest,
          );
  }
  if (!status.upstream) {
    if (!status.remote) {
      return const QuickAction('Publish repository', QuickKind.openPublish);
    }
    if (ahead) return pushOrCreate();
    return openPr
        ? upToDate
        : const QuickAction.hint('No local commits to push.', 'Push');
  }
  if (ahead && behind) {
    return const QuickAction.hint(
      'Branch has diverged from upstream. Rebase/merge first.',
      'Sync ref',
    );
  }
  if (behind) return const QuickAction('Pull', QuickKind.runPull);
  if (ahead) return pushOrCreate();
  if (!openPr && !defaultRef && (status.aheadOfDefault ?? status.ahead) > 0) {
    return QuickAction.run(
      'Create ${terms.short}',
      BridgeGitAction.createPullRequest,
    );
  }
  return upToDate;
}

List<(MenuItem, String?)> buildMenuItems(
  BridgeGitStatus? status, {
  required bool busy,
}) {
  if (status == null) return const [];
  final terms = terminologyFor(status);
  final branch = status.branch != null;
  final openPr = status.pullRequest?.state == 'open';
  final behind = status.behind > 0;
  final ahead = status.ahead > 0;
  final reachable = status.upstream || status.remote;
  String? reason(String? why) => busy ? 'Git action in progress.' : why;
  final commit = reason(
    status.changes.isEmpty
        ? 'Worktree is clean. Make changes before committing.'
        : null,
  );
  if (!status.remote) return [(MenuItem.commit, commit)];
  final push = reason(switch (()) {
    _ when !branch => 'Detached HEAD: check out a branch before pushing.',
    _ when behind => 'Branch is behind upstream. Pull/rebase before pushing.',
    _ when !reachable => 'Add an “origin” remote before pushing.',
    _ when !ahead => 'No local commits to push.',
    _ => null,
  });
  if (openPr) return [(MenuItem.commit, commit), (MenuItem.push, push)];
  final create = reason(switch (()) {
    _ when !branch =>
      'Detached HEAD: check out a branch before creating a ${terms.singular}.',
    _ when !reachable =>
      'Add an “origin” remote before creating a ${terms.singular}.',
    _ when (status.aheadOfDefault ?? status.ahead) <= 0 =>
      'No local commits to include in a ${terms.singular}.',
    _ when behind =>
      'Branch is behind upstream. Pull/rebase before creating a ${terms.singular}.',
    _ => null,
  });
  return [
    (MenuItem.commit, commit),
    (MenuItem.push, push),
    (MenuItem.createPullRequest, create),
  ];
}

({String title, String description, String continueLabel}) defaultBranchCopy(
  BridgeGitAction action,
  String branch, {
  required bool includesCommit,
  required Terminology terms,
}) {
  final pushes =
      action == BridgeGitAction.push || action == BridgeGitAction.commitPush;
  final name = pushes
      ? (includesCommit ? 'Commit & push' : 'Push')
      : '${includesCommit ? 'Commit, push' : 'Push'} & create ${terms.short}';
  final does = switch ((includesCommit, pushes)) {
    (true, true) => 'commit and push changes',
    (false, true) => 'push local commits',
    (true, false) => 'commit, push, and create a ${terms.singular}',
    (false, false) => 'push local commits and create a ${terms.singular}',
  };
  return (
    title: '$name ${pushes ? 'to' : 'from'} default ref?',
    description:
        'This action will $does on “$branch”. You can continue on this ref or '
        'create a feature ref and run the same action there.',
    continueLabel: pushes ? '$name to $branch' : name,
  );
}

String? featureBranchUnavailable(
  BridgeGitAction action,
  String branch, {
  required bool changes,
}) {
  if (!changes) {
    return 'There are no changes to commit, so a feature branch can’t be named. Create a branch '
        'yourself or continue on $branch.';
  }
  if (action == BridgeGitAction.push ||
      action == BridgeGitAction.createPullRequest) {
    return 'This action doesn’t commit your changes, so a feature branch can’t be named. '
        'Create a branch yourself or continue on $branch.';
  }
  return null;
}

String elapsed(Duration duration) {
  final seconds = duration.inSeconds;
  if (seconds < 60) return '${seconds}s';
  return '${seconds ~/ 60}m ${seconds % 60}s';
}
