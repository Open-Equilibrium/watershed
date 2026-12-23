import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/git.dart';
import 'package:liquid/src/session/backend.dart';
import 'package:liquid/src/session/git_state.dart';

import 'fake_backend.dart';

const commit = BridgeGitAction.commit;
const commitPush = BridgeGitAction.commitPush;
const push = BridgeGitAction.push;
const createPr = BridgeGitAction.createPullRequest;
const commitPushPr = BridgeGitAction.commitPushPullRequest;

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
  BridgeBranchPullRequest? pullRequest,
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

class SteppedGit() extends FakeGit {
  final progress = StreamController<BridgeGitProgress>();

  @override
  Stream<BridgeGitProgress> run(
    BridgeGitAction action, {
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
}
