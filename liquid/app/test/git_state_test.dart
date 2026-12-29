import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/git.dart';
import 'package:liquid/src/rust/third_party/meta_harness_core.dart';
import 'package:liquid/src/session/backend.dart';
import 'package:liquid/src/session/git_state.dart';

import 'fake_backend.dart';

const commit = GitAction.commit;
const commitPush = GitAction.commitPush;
const push = GitAction.push;
const createPr = GitAction.createPullRequest;
const commitPushPr = GitAction.commitPushPullRequest;

BridgeGitStatus checkout({
  String? branch = 'feature/x',
  bool defaultBranch = false,
  String? provider = 'github',
  bool remote = true,
  bool upstream = true,
  bool changed = false,
  int ahead = 0,
  int behind = 0,
  int? aheadOfDefault,
  BranchPullRequest? pullRequest,
}) => gitStatusOf(
  branch: branch,
  defaultBranch: defaultBranch,
  provider: provider,
  remote: remote,
  upstream: upstream,
  changes: changed ? [fileOf('a.dart')] : const [],
  ahead: ahead,
  behind: behind,
  aheadOfDefault: aheadOfDefault,
  pullRequest: pullRequest,
);

const _merged = BranchPullRequest(
  number: 7,
  title: 'Add a feature',
  url: 'https://github.com/o/r/pull/7',
  state: 'merged',
  draft: false,
  base: 'main',
);

class SteppedGit() extends FakeGit {
  final progress = StreamController<BridgeGitProgress>();

  @override
  Stream<BridgeGitProgress> run(
    GitAction action, {
    String? message,
    List<String>? files,
    bool featureBranch = false,
  }) {
    calls.add('run ${action.name} message=$message');
    return progress.stream;
  }
}

void main() {
  late List<String> errors;

  setUp(() => errors = []);

  GitState gitState(GitBackend git) {
    final state = GitState(
      git,
      onError: (title, message) => errors.add('$title: $message'),
    );
    addTearDown(state.dispose);
    return state;
  }

  test(
    'pull and initialize show their result, and a failure is named',
    () async {
      final git = FakeGit();
      final state = gitState(git);
      await state.pull();
      expect(git.calls, ['pull']);
      expect(state.result.value, (title: 'Pulled', description: 'Up to date'));
      expect(state.running.value, isNull);
      await gitState(FakeGit()..failures['pull'] = 'offline').pull();
      expect(errors, ['Pull failed: offline']);

      await state.initialize();
      expect(git.calls, ['pull', 'init']);
      expect(state.running.value, isNull);
      await gitState(FakeGit()..failures['init'] = 'no permission')
          .initialize();
      expect(errors.last, 'Git initialization failed: no permission');
    },
  );

  testWidgets('a merged pull request that could not be read is read again '
      'until it is shown', (tester) async {
    final git = FakeGit(status: checkout(pullRequest: _merged))
      ..failures['pullRequest'] = 'offline';
    final state = gitState(git);
    void shown() {}
    state.pullRequest.addListener(shown);
    await tester.pumpAndSettle();
    expect(state.pullRequest.value, isNull);
    expect(errors, isEmpty);

    await tester.pump(pullRequestInterval(const []));
    await tester.pumpAndSettle();
    expect(state.pullRequest.value?.number, _merged.number);
    expect(git.reads['pullRequest'], 2);
    await tester.pump(pullRequestInterval(const []));
    expect(git.reads['pullRequest'], 2);

    git.failures['pullRequest'] = 'offline';
    await state.refreshPullRequest();
    expect(errors, ['Could not read this pull request: offline']);
    expect(state.pullRequest.value?.number, _merged.number);
    state.pullRequest.removeListener(shown);
  });
}
