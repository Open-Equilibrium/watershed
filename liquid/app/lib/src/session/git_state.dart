import 'dart:async';

import 'package:flutter/foundation.dart';

import '../foreground_timer.dart';
import '../rust/api/events.dart';
import '../rust/api/git.dart';
import '../rust/api/session.dart';
import '../rust/third_party/meta_harness_core.dart';
import 'backend.dart';
import 'reads.dart';

typedef Terminology = ({String singular, String short});

Terminology terminologyFor(BridgeGitStatus? status) =>
    status?.provider?.toLowerCase() == 'gitlab'
    ? (singular: 'merge request', short: 'MR')
    : (singular: 'pull request', short: 'PR');

enum QuickKind() {
  runAction,
  runPull,
  openPublish,
  showHint,
}

@immutable
class QuickAction {
  const QuickAction(this.label, this.kind) : action = null, hint = null;

  const QuickAction.run(this.label, GitAction this.action)
    : kind = .runAction,
      hint = null;

  const QuickAction.hint(String this.hint, [this.label = 'Commit'])
    : kind = .showHint,
      action = null;

  final String label;
  final QuickKind kind;
  final GitAction? action;
  final String? hint;
}

enum MenuItem() {
  commit,
  push,
  createPullRequest,
}

typedef GitResult = ({String title, String? description});

typedef PendingLineComment = ({
  String path,
  BridgeReviewComment shown,
  BridgeLineComment sent,
});

typedef GitRunning = ({String label, String? output, DateTime since});

Future<BridgeGitStatus> checkCheckout(
  GitBackend git,
  BridgeGitStatus? shown, {
  bool checkFiles = true,
  bool checkHead = true,
  bool checkRemote = false,
}) async {
  if (shown == null) throw StateError('Git status is unavailable. Try again.');
  final now = await git.status(localOnly: !checkRemote);
  if (shown.repository != now.repository || shown.branch != now.branch) {
    throw StateError(
      '${shown.branch ?? 'Detached HEAD'} is no longer checked out. Review the checkout again.',
    );
  }
  if (checkHead && shown.headSha != now.headSha) {
    throw StateError('The checked-out commit changed. Review it again.');
  }
  if (checkRemote &&
      (shown.remote != now.remote || shown.upstream != now.upstream)) {
    throw StateError('The remote or upstream changed. Review it again.');
  }
  if (checkFiles && !listEquals(shown.changes, now.changes)) {
    throw StateError('The working tree changed. Review the changes again.');
  }
  return now;
}

bool hasFolders(List<BridgeFileChange> files) =>
    files.any((file) => file.path.endsWith('/'));

Future<List<BridgeFileChange>> commitFiles(
  GitBackend git,
  List<BridgeFileChange> changes,
) async {
  if (!hasFolders(changes)) return changes;
  final BridgeDiffFiles diff;
  try {
    diff = await git.diffFiles(
      const .new(kind: .workingTree),
      hideWhitespace: false,
    );
  } on Object {
    return changes;
  }
  if (diff.incomplete) return changes;
  final files = <String, BridgeFileChange>{};
  for (final change in changes) {
    if (!change.path.endsWith('/')) {
      files[change.path] = change;
      continue;
    }
    final inside = diff.files.where(
      (file) => file.path.startsWith(change.path) && !file.path.endsWith('/'),
    );
    if (inside.isEmpty) files[change.path] = change;
    for (final file in inside) {
      files[file.path] = file;
    }
  }
  return files.values.toList();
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

Duration pullRequestInterval(List<PullRequestCheck> checks) => Duration(
  seconds:
      checks.isEmpty ||
          checks.any(
            (check) =>
                check.status == 'pending' || check.status == 'action-required',
          )
      ? 45
      : 60,
);

class GitState(
  final GitBackend _git, {
  final bool Function()? online,
  required final void Function(String title, String message) onError,
}) {
  this {
    _watch = _git.watch().listen((next) {
      problem.value = null;
      status.value = next;
      _follow(next.pullRequest);
    }, onError: (Object error) => problem.value = 'Git status is unavailable.');
  }

  late final StreamSubscription<BridgeGitStatus> _watch;

  final status = ValueNotifier<BridgeGitStatus?>(null);
  final problem = ValueNotifier<String?>(null);
  final running = ValueNotifier<GitRunning?>(null);
  final result = ValueNotifier<GitResult?>(null);
  late final pullRequest = WatchedValue<BridgePullRequestDetail?>(
    null,
    onWatched: () => unawaited(readPullRequest()),
    onUnwatched: () {
      _pullTimer?.cancel();
      _pullAttempt++;
    },
  );
  Timer? _resultTimer;
  ForegroundTimer? _pullTimer;
  int _pullAttempt = 0;
  bool _pullProblemTold = false;
  BranchPullRequest? _followed;

  void _follow(BranchPullRequest? pr) {
    final followed = _followed;
    if (pr?.number == followed?.number &&
        pr?.state == followed?.state &&
        pr?.draft == followed?.draft) {
      return;
    }
    _followed = pr;
    _pullProblemTold = false;
    _pullAttempt++;
    _pullTimer?.cancel();
    pullRequest.value = null;
    if (pr != null && pullRequest.watched) {
      unawaited(readPullRequest());
    }
  }

  Future<void> readPullRequest() => _readPullRequest((error) {
    if (pullRequest.value != null || _pullProblemTold) return;
    _pullUnread(error);
  });

  Future<void> refreshPullRequest() => _readPullRequest(_pullUnread);

  void _pullUnread(Object error) {
    _pullProblemTold = true;
    onError('Could not read this pull request', '$error');
  }

  Future<void> _readPullRequest(void Function(Object error) failed) async {
    final number = _followed?.number;
    if (number == null) return;
    _pullTimer?.cancel();
    final attempt = ++_pullAttempt;
    try {
      final detail = await _git.pullRequest(number);
      if (attempt == _pullAttempt) pullRequest.value = detail;
    } on Object catch (error) {
      if (attempt == _pullAttempt) failed(error);
    }
    if (attempt == _pullAttempt) _schedulePullRequest();
  }

  void _schedulePullRequest() {
    _pullTimer?.cancel();
    if (!pullRequest.watched ||
        _followed?.state != 'open' && pullRequest.value != null) {
      return;
    }
    _pullTimer = ForegroundTimer(
      pullRequestInterval(pullRequest.value?.checks ?? const []),
      () {
        if (online?.call() == false) {
          _schedulePullRequest();
        } else {
          unawaited(readPullRequest());
        }
      },
    );
  }

  bool get busy => running.value != null;

  bool get gitThread =>
      problem.value == null && (status.value?.repository ?? false);

  GitBackend get backend => _git;

  QuickAction quickAction() => resolveQuickAction(status.value, busy: busy);

  List<(MenuItem, String?)> menuItems() =>
      buildMenuItems(status.value, busy: busy);

  Future<String?> run(
    GitAction action,
    BridgeGitStatus shown, {
    String? message,
    List<BridgeFileChange>? files,
    List<BridgeFileChange>? reviewed,
    void Function(BridgeGitStatus, List<BridgeFileChange>)? refresh,
    bool featureBranch = false,
  }) async {
    if (busy) return 'Git action in progress.';
    _showResult(null);
    _progress('Starting source control action…');
    String? failure =
        'Git stopped reporting progress. Check the branch before trying again.';
    try {
      List<String>? paths;
      if (action == .commit ||
          action == .commitPush ||
          action == .commitPushPullRequest ||
          action == .finishOperation) {
        final before = reviewed ?? shown.changes;
        final now = await checkCheckout(
          _git,
          shown,
          checkFiles: false,
          checkHead: refresh == null || shown.branch == null,
        );
        final moved = shown.headSha != now.headSha;
        final current = await commitFiles(_git, now.changes);
        if (!_git.open) {
          throw StateError('The checkout closed before the commit.');
        }
        final names = {for (final file in current) file.path};
        final chosen = files ?? before;
        final missing = [
          for (final file in chosen)
            if (!names.contains(file.path)) file.shown,
        ];
        final added = names.difference({for (final file in before) file.path});
        if (moved ||
            missing.isNotEmpty ||
            (added.isNotEmpty &&
                (hasFolders(shown.changes) || action == .finishOperation))) {
          refresh?.call(now, current);
          status.value = now;
          throw StateError(
            [
              if (moved) 'The checked-out commit changed.',
              if (missing.isNotEmpty)
                'No longer changed: ${missing.join(", ")}.',
              if (added.isNotEmpty) 'New files are excluded.',
              'Review the updated list.',
            ].join(' '),
          );
        }
        for (final file in chosen) {
          if (file.path.endsWith('/')) {
            throw StateError(
              'Deselect ${file.shown} before committing. Git could not list its files.',
            );
          }
        }
        if (action == .finishOperation) {
          if (!setEquals(names, {for (final file in chosen) file.path})) {
            throw StateError('Select every file to finish the operation.');
          }
        } else {
          paths = [for (final file in chosen) file.path];
        }
      }
      await for (final step in _git.run(
        action,
        expectedBranch: shown.branch,
        message: message,
        files: paths,
        featureBranch: featureBranch,
      )) {
        switch (step.kind) {
          case .phase:
            _progress(step.text);
          case .hook:
            _progress('Running ${step.text}…');
          case .output:
            _progress(running.value!.label, step.text);
          case .finished:
            _showResult((title: step.text, description: step.description));
            failure = null;
          case .failed:
            failure = step.text;
        }
      }
    } on Object catch (error) {
      failure = '$error';
    } finally {
      running.value = null;
    }
    if (failure != null) onError('Git action failed', failure);
    return failure;
  }

  Future<void> pull(BridgeGitStatus shown) =>
      _whileBusy('Pulling latest changes…', 'Pull failed', () async {
        await checkCheckout(_git, shown, checkFiles: false, checkRemote: true);
        final (title, description) = await _git.pull();
        _showResult((title: title, description: description));
      });

  Future<void> initialize() =>
      _whileBusy('Initializing…', 'Git initialization failed', _git.init);

  void _progress(String label, [String? output]) => running.value = (
    label: label,
    output: output,
    since: running.value?.since ?? .now(),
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
    _pullAttempt++;
    _followed = null;
    unawaited(_watch.cancel());
    _git.close();
  }
}

QuickAction resolveQuickAction(BridgeGitStatus? status, {required bool busy}) {
  if (busy) return const .hint('Git action in progress.');
  if (status == null) {
    return const .hint('Git status is unavailable.');
  }
  final terms = terminologyFor(status);
  final openPr = status.pullRequest?.state == 'open';
  final ahead = status.ahead > 0;
  final behind = status.behind > 0;
  final defaultRef = status.defaultBranch;
  const upToDate = QuickAction.hint('Branch is up to date. No action needed.');
  QuickAction pushOrCreate() => openPr || defaultRef
      ? const .run('Push', .push)
      : .run('Push & create ${terms.short}', .createPullRequest);
  if (status.branch == null) {
    return .hint(
      'Create and checkout a ref before pushing or opening a ${terms.singular}.',
    );
  }
  if (status.changes.isNotEmpty) {
    if (behind || (!status.upstream && !status.remote)) {
      return const .run('Commit', .commit);
    }
    return openPr || defaultRef
        ? const .run('Commit & push', .commitPush)
        : .run('Commit, push & ${terms.short}', .commitPushPullRequest);
  }
  if (!status.upstream) {
    if (!status.remote) {
      return const QuickAction('Publish repository', .openPublish);
    }
    if (ahead) return pushOrCreate();
    return openPr ? upToDate : const .hint('No local commits to push.', 'Push');
  }
  if (ahead && behind) {
    return const .hint(
      'Branch has diverged from upstream. Rebase/merge first.',
      'Sync ref',
    );
  }
  if (behind) return const QuickAction('Pull', .runPull);
  if (ahead) return pushOrCreate();
  if (!openPr && !defaultRef && (status.aheadOfDefault ?? status.ahead) > 0) {
    return .run('Create ${terms.short}', .createPullRequest);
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
  String? reason(String? why) => busy ? 'Git action in progress.' : why;
  final commit = reason(
    status.changes.isEmpty
        ? 'Worktree is clean. Make changes before committing.'
        : null,
  );
  if (!status.remote) return [(.commit, commit)];
  final push = reason(switch (()) {
    _ when !branch => 'Detached HEAD: check out a branch before pushing.',
    _ when behind => 'Branch is behind upstream. Pull/rebase before pushing.',
    _ when !ahead => 'No local commits to push.',
    _ => null,
  });
  if (openPr) return [(.commit, commit), (.push, push)];
  final create = reason(switch (()) {
    _ when !branch =>
      'Detached HEAD: check out a branch before creating a ${terms.singular}.',
    _ when (status.aheadOfDefault ?? status.ahead) <= 0 =>
      'No local commits to include in a ${terms.singular}.',
    _ when behind =>
      'Branch is behind upstream. Pull/rebase before creating a ${terms.singular}.',
    _ => null,
  });
  return [(.commit, commit), (.push, push), (.createPullRequest, create)];
}

({String title, String description, String continueLabel}) defaultBranchCopy(
  GitAction action,
  String branch, {
  required bool includesCommit,
  required Terminology terms,
}) {
  final pushes = action == .push || action == .commitPush;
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
  GitAction action,
  String branch, {
  required bool changes,
}) {
  if (!changes) {
    return 'There are no changes to commit, so a feature branch can’t be named. Create a branch '
        'yourself or continue on $branch.';
  }
  if (action == .push || action == .createPullRequest) {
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
