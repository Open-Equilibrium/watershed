import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/checkout_pull_request.dart';
import 'package:liquid/src/agent/git_actions.dart';
import 'package:liquid/src/agent/publish_dialog.dart';
import 'package:liquid/src/agent/pull_request_checkout.dart';
import 'package:liquid/src/agent/pull_request_rows.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/owned_subtree.dart';
import 'package:liquid/src/rust/api/git.dart';
import 'package:liquid/src/rust/third_party/meta_harness_core.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/workspace/markdown_view.dart';

import 'fake_backend.dart';
import 'focus_kit.dart';
import 'steps_kit.dart';

FakeGit _prGit(String action, {List<PullRequestCheck> checks = const []}) =>
    FakeGit(status: gitStatusOf(pullRequest: pullRequestOf()))
      ..detail = pullRequestDetailOf(
        action: action,
        mergeMethods: const ['rebase', 'squash'],
        checks: checks,
      );

VoidCallback? onPressed(WidgetTester tester, Finder finder) =>
    tester.widget<PrimaryButton>(finder).onPressed;

Future<SessionState> pumpIn(
  WidgetTester tester,
  FakeGit git,
  Widget Function(SessionState state) body,
) async {
  final state = SessionState(FakeAgentHost(git: git))
    ..chooseStartRoot(acmeRoot);
  addTearDown(state.dispose);
  await pumpApp(tester, Scaffold(body: body(state)));
  return state;
}

Future<SessionState> pumpGit(WidgetTester tester, FakeGit git) => pumpIn(
  tester,
  git,
  (state) => Column(
    children: [
      GitActionsControl(state: state),
      PullRequestRows(state: state, onOpen: () {}),
    ],
  ),
);

Future<SessionState> pumpCheckout(
  WidgetTester tester,
  FakeGit git, {
  String? reference,
  bool listed = false,
}) async {
  final state = await pumpIn(
    tester,
    git,
    (state) => Builder(
      builder: (context) => TextButton(
        onPressed: () => showCheckoutPullRequestDialog(
          context,
          state,
          listed ? null : gitStatusOf(),
          git: git,
          reference: reference,
        ),
        child: const Text('Open'),
      ),
    ),
  );
  await tap(tester, find.text('Open'));
  if (reference != null) {
    await tester.pump(const Duration(milliseconds: 450));
    await tester.pumpAndSettle();
  }
  return state;
}

class _SlowAction({super.status}) extends FakeGit {
  final out = StreamController<BridgeGitProgress>();
  @override
  Stream<BridgeGitProgress> run(
    GitAction action, {
    required String? expectedBranch,
    String? message,
    List<String>? files,
    bool featureBranch = false,
  }) => out.stream;
}

class _Checking() extends FakeGit {
  Completer<void>? reading;

  @override
  Future<BridgeGitStatus> status({bool localOnly = false}) async {
    await reading?.future;
    return current;
  }
}

class _SlowCheckout() extends FakeGit {
  final done = Completer<void>();

  @override
  Future<BridgeCheckedOut> checkOutPullRequest(
    String reference, {
    required bool worktree,
  }) async {
    final checked = await super.checkOutPullRequest(
      reference,
      worktree: worktree,
    );
    await done.future;
    return checked;
  }
}

void main() {
  setUp(() {
    ChatMarkdown.read = (text) => plainMarkdown(text, true);
  });

  testWidgets('a checkout that ends after another agent host took the address '
      'starts nothing there', (tester) async {
    final git = _SlowCheckout();
    final state = await pumpCheckout(tester, git, reference: '42');
    await tap(tester, find.text('Worktree'));
    expect(git.calls, contains('check out 42 worktree=true'));
    final other = FakeAgentHost()..environment = 'other-env';
    await state.addHost(null, other);
    await tester.pumpAndSettle();
    await letArrive(tester, git.done);
    expect(state.thread.worktree.value, '/worktrees/feature');
    expect(state.thread.key.environment, isNot(other.environment));
    state.thread.model.value = choiceOf('claude-opus-5-5');
    expect(await state.thread.send('Fix the checkout'), isFalse);
    expect(other.calls.where((call) => call.startsWith('start ')), isEmpty);
  });

  testWidgets(
    'an action on the default branch asks first: Abort runs nothing, Continue runs it there',
    (tester) async {
      final git = FakeGit(status: gitStatusOf(ahead: 1));
      final state = await pumpGit(tester, git);
      await tap(tester, find.text('Push'));
      expectOne(find.text('Push to default ref?'));
      expectOne(find.textContaining('on “main”'));
      expect(
        onPressed(
          tester,
          find.widgetWithText(
            PrimaryButton,
            'Check out feature branch & continue',
          ),
        ),
        isNull,
      );
      await tap(tester, find.text('Abort'));
      expect(git.calls, isEmpty);
      await tap(tester, find.text('Push'));
      git.current = gitStatusOf(ahead: 1, changes: [fileOf('later')]);
      await tap(tester, find.text('Push to main'));
      expect(git.calls, ['run push message=null files=null feature=false']);
      await state.dispose();
    },
  );

  testWidgets('a checkout that fails keeps the dialog open with the reason', (
    tester,
  ) async {
    await pumpCheckout(
      tester,
      (FakeGit()..failures['checkOutPullRequest'] = Exception('locked')),
      reference: '42',
    );
    await tap(tester, find.widgetWithText(SecondaryButton, 'Local'));
    expectTextWith('Failed to prepare');
    expectOne(find.text('Checkout pull request'));
  });

  testWidgets('Merge asks first, then merges the shown head with the picked '
      'method', (tester) async {
    final git = _prGit('merge');
    final state = await pumpGit(tester, git);
    await tap(tester, find.text('Merge…'));
    expectOne(find.text('Merge pull request?'));
    expectTextWith(RegExp('#7.*Rebase'));
    await tap(tester, find.text('Cancel'));
    expect(git.calls, isEmpty);
    await tap(tester, find.text('Merge…'));
    await tap(tester, find.widgetWithText(PrimaryButton, 'Merge'));
    expect(git.calls, ['pr 7 merge merge=rebase head=abc1234']);

    git.failures['runPullRequestAction'] = Exception('host refused');
    await tap(tester, find.text('Merge…'));
    await tap(tester, find.widgetWithText(PrimaryButton, 'Merge'));
    expect(state.notice.value?.text, contains('host refused'));
    expectOne(find.text('Merge…'));
  });

  testWidgets('a publish that fails after its dialog is gone says so', (
    tester,
  ) async {
    final git = FakeGit();
    final state = await pumpIn(
      tester,
      git,
      (state) => Builder(
        builder: (context) => TextButton(
          onPressed: () => showPublishDialog(context, state, git, git.current),
          child: const Text('Open'),
        ),
      ),
    );
    await tap(tester, find.text('Open'));
    await typeInto(tester, find.byType(TextField), 'owner/repo');
    final running = git.gates['publish'] = Completer<void>();
    git.failures['publish'] = Exception('offline');
    await tester.tap(find.text('Publish'));
    await tester.pumpWidget(const SizedBox());
    await letArrive(tester, running);
    expect(state.notice.value?.text, contains('offline'));
  });

  testWidgets('publishing without a commit says that nothing was pushed', (
    tester,
  ) async {
    final git = FakeGit(status: gitStatusOf(remote: false, upstream: false));
    await pumpGit(tester, git);
    await tap(tester, find.text('Publish repository'));
    await typeInto(tester, find.byType(TextField), 'owner/project');
    await tap(tester, find.text('Publish'));
    expect(git.calls.last, 'publish github owner/project public=false');
    expectNoText('Repository published');
    expectTextWith('Nothing was pushed');
  });

  test('a Git problem goes away with the next status', () async {
    final git = FakeGit();
    final state = GitState(git, onError: (_, _) {});
    addTearDown(state.dispose);
    await pumpEventQueue();
    git.statuses.addError('offline');
    await pumpEventQueue();
    expect(state.problem.value, isNotNull);
    git.change(gitStatusOf());
    await pumpEventQueue();
    expect(state.problem.value, isNull);
  });

  testWidgets('a pull request that cannot be read is told once', (
    tester,
  ) async {
    final git = _prGit('merge')..failures['pullRequest'] = 'offline';
    final told = <String>[];
    final state = GitState(git, onError: (_, message) => told.add(message));
    addTearDown(state.dispose);
    void shown() {}
    state.pullRequest.addListener(shown);
    await tester.pumpAndSettle();
    expect(told, ['offline']);
    git.failures['pullRequest'] = 'still offline';
    await tester.pump(pullRequestInterval(const []));
    expect(told, ['offline']);
    state.pullRequest.removeListener(shown);
  });

  testWidgets('a watched pull request resumes polling after an outage', (
    tester,
  ) async {
    final git = _prGit('merge');
    var online = true;
    final state = GitState(git, online: () => online, onError: (_, _) {});
    addTearDown(state.dispose);
    void shown() {}
    state.pullRequest.addListener(shown);
    await tester.pumpAndSettle();
    final wait = pullRequestInterval(state.pullRequest.value!.checks);
    final reads = git.reads['pullRequest'];
    online = false;
    await tester.pump(wait);
    expect(git.reads['pullRequest'], reads);
    online = true;
    git.detail = pullRequestDetailOf(number: 7, action: 'checkout');
    git.change(gitStatusOf(pullRequest: state.status.value!.pullRequest));
    await tester.pump(wait);
    state.pullRequest.removeListener(shown);
    expect(state.pullRequest.value, same(git.detail));
  });

  testWidgets('polling stops when the last pull request reader leaves', (
    tester,
  ) async {
    final git = _prGit('merge');
    final state = GitState(git, onError: (_, _) {});
    addTearDown(state.dispose);
    void shown() {}
    state.pullRequest.addListener(shown);
    await tester.pumpAndSettle();
    final first = state.pullRequest.value!;
    git.detail = pullRequestDetailOf(number: 7, action: 'checkout');
    tester.binding.handleAppLifecycleStateChanged(.inactive);
    tester.binding.handleAppLifecycleStateChanged(.hidden);
    await tester.pump(pullRequestInterval(first.checks));
    final hidden = state.pullRequest.value;
    tester.binding.handleAppLifecycleStateChanged(.inactive);
    tester.binding.handleAppLifecycleStateChanged(.resumed);
    await tester.pump();
    expect(hidden, same(first));
    expect(state.pullRequest.value, same(git.detail));
    final resumed = state.pullRequest.value;
    git.detail = first;
    state.pullRequest.removeListener(shown);
    await tester.pump(pullRequestInterval(first.checks));
    expect(state.pullRequest.value, same(resumed));
    state.pullRequest.addListener(shown);
    await tester.pumpAndSettle();
    expect(state.pullRequest.value, same(git.detail));
    state.pullRequest.removeListener(shown);
  });

  testWidgets('a merged pull request that could not be read is read again', (
    tester,
  ) async {
    const merged = BranchPullRequest(
      number: 7,
      title: 'Add a feature',
      url: 'https://github.com/o/r/pull/7',
      state: 'merged',
      draft: false,
      base: 'main',
    );
    final git = FakeGit(status: gitStatusOf(pullRequest: merged))
      ..failures['pullRequest'] = 'offline';
    final state = GitState(git, onError: (_, _) {});
    addTearDown(state.dispose);
    void shown() {}
    state.pullRequest.addListener(shown);
    await tester.pumpAndSettle();
    await tester.pump(pullRequestInterval(const []));
    expect(state.pullRequest.value?.number, 7);
    state.pullRequest.removeListener(shown);
  });

  testWidgets(
    'a turn starting during the checkout check prevents a local switch',
    (tester) async {
      final git = _Checking();
      final state = await pumpCheckout(tester, git, reference: '42');
      final gate = git.reading = Completer<void>();
      await tester.tap(find.widgetWithText(SecondaryButton, 'Local'));
      await tester.pump();
      state.thread.status.value = RunStatus.running;
      await letArrive(tester, gate);
      expect(git.calls, ['resolve 42']);
    },
  );

  testWidgets('a turn that starts before a pull request checkout is chosen '
      'checks nothing out', (tester) async {
    final git = FakeGit();
    final state = await pumpCheckout(tester, git, reference: '42');
    state.thread.status.value = RunStatus.running;
    await tap(tester, find.widgetWithText(SecondaryButton, 'Local'));
    expect(git.calls, ['resolve 42']);
  });

  testWidgets(
    'Fix checks the pull request out in a worktree and opens the start page with the fix in the composer',
    (tester) async {
      final git = _prGit(
        'fix',
        checks: const [PullRequestCheck(name: 'lint', status: 'failure')],
      );
      final state = await pumpGit(tester, git);
      await tap(tester, find.text('Fix'));
      expect(git.calls, ['pr worktree https://github.com/o/r/pull/7']);
      expect(
        (
          state.thread.session,
          state.thread.worktree.value,
          state.thread.newWorktree.value,
          state.composerDrafts.composer.text,
        ),
        (null, '/worktrees/pr', false, 'Fix the checks'),
      );
    },
  );

  testWidgets(
    'a pull refuses a different checkout even before the watcher reports it',
    (tester) async {
      final git = FakeGit(status: gitStatusOf(behind: 1));
      final state = await pumpGit(tester, git);
      git.current = gitStatusOf(branch: 'release');
      await tap(tester, find.text('Pull'));
      expect(git.localRefresh, isFalse);
      expect(git.calls, isEmpty);
      expect(state.notice.value?.text, contains('main'));
    },
  );

  testWidgets('a stacked commit refreshes vanished paths before retry', (
    tester,
  ) async {
    final git = FakeGit(
      status: gitStatusOf(changes: [fileOf('keep'), fileOf('gone')]),
    );
    final state = await pumpGit(tester, git);
    await tap(tester, find.text('Commit & push'));
    git.current = gitStatusOf(changes: [fileOf('keep'), fileOf('later')]);
    final confirm = find.text('Commit & push to main');
    await tap(tester, confirm);
    expect(git.calls, isEmpty);
    expectOne(find.text('later'));
    await tap(tester, confirm);
    expect(git.calls, ['run commitPush message=null files=keep feature=false']);
    await state.dispose();
  });

  testWidgets('a stacked commit uses only the files on the confirmation', (
    tester,
  ) async {
    final git = FakeGit(status: gitStatusOf(changes: [fileOf('a')]));
    final state = await pumpGit(tester, git);
    await tap(tester, find.text('Commit & push'));
    git.change(gitStatusOf(changes: [fileOf('a'), fileOf('later')]));
    await tester.pump();
    await tap(tester, find.text('Commit & push to main'));
    expect(git.calls, ['run commitPush message=null files=a feature=false']);
    await state.dispose();
  });

  testWidgets(
    'publish keeps the chosen visibility and name if the checkout moves',
    (tester) async {
      final git = FakeGit(status: gitStatusOf(remote: false, upstream: false));
      await pumpGit(tester, git);
      await tap(tester, find.text('Publish repository'));
      await typeInto(tester, find.byType(TextField), 'owner/project');
      await tap(tester, find.text('Public'));
      git.current = gitStatusOf(
        branch: 'release',
        remote: false,
        upstream: false,
      );
      await tap(tester, find.text('Publish'));
      expect(git.calls, isEmpty);
      expectTextWith('main');
      expectTexts(['owner/project', 'Anyone on the web']);
    },
  );

  testWidgets(
    'a local checkout refuses changes made while choosing a pull request',
    (tester) async {
      final git = FakeGit();
      await pumpCheckout(tester, git, reference: '42');
      git.current = gitStatusOf(changes: [fileOf('late')]);
      await tap(tester, find.text('Local'));
      expect(git.calls, ['resolve 42']);
      expectTextWith('changes');
      expectText('Checkout pull request');
    },
  );

  testWidgets('a refused push stays on the branch named by the confirmation', (
    tester,
  ) async {
    final git = FakeGit(status: gitStatusOf(ahead: 1));
    await pumpGit(tester, git);
    await tap(tester, find.text('Push'));
    git.change(gitStatusOf(branch: 'release'));
    git.steps = [progressOf(.failed, 'main is no longer checked out')];
    await tester.pump();
    await tap(tester, find.text('Push to main'));
    expect(git.expectedBranch, 'main');
    expectTextWith('main is no longer checked out');
    expectText('Push to main');
  });

  testWidgets(
    'a listed pull request checks out locally without watched status',
    (tester) async {
      final git = FakeGit();
      await pumpCheckout(tester, git, reference: '42', listed: true);
      await tap(tester, find.text('Local'));
      expect(git.calls, contains('check out 42 worktree=false'));
    },
  );

  testWidgets('In this repository refuses a checkout changed under the menu', (
    tester,
  ) async {
    final git = FakeGit();
    final state = await pumpIn(
      tester,
      git,
      (state) => PullRequestCheckOut(
        state: state,
        git: git,
        url: '42',
        start: startOf(state.thread),
      ),
    );
    await tap(tester, find.text('Check out'));
    git.current = gitStatusOf(branch: 'release');
    await tap(tester, find.text('In this repository'));
    expect(git.calls, isEmpty);
    expect(state.notice.value?.text, contains('main'));
    await tap(tester, find.text('Check out'));
    await tap(tester, find.text('In this repository'));
    expect(git.calls, ['check out 42 worktree=false']);
  });

  testWidgets('an outside file edit does not prevent a pull or publication', (
    tester,
  ) async {
    final git = FakeGit(status: gitStatusOf(behind: 1));
    final state = await pumpGit(tester, git);
    git.current = gitStatusOf(behind: 1, changes: [fileOf('late')]);
    await tap(tester, find.text('Pull'));
    expect(git.calls, ['pull']);
    await tester.pump(const Duration(seconds: 10));
    git.change(gitStatusOf(remote: false, upstream: false));
    await tester.pumpAndSettle();
    await tap(tester, find.text('Publish repository'));
    await typeInto(tester, find.byType(TextField), 'owner/project');
    git.current = gitStatusOf(
      remote: false,
      upstream: false,
      changes: [fileOf('late')],
    );
    await tap(tester, find.text('Publish'));
    expect(git.calls.last, 'publish github owner/project public=false');
    await state.dispose();
  });

  testWidgets('a failed commit still names its original thread after leaving', (
    tester,
  ) async {
    final git = _SlowAction(status: gitStatusOf(changes: [fileOf('a')]));
    final owner = ValueNotifier(true);
    final state = await pumpIn(
      tester,
      git,
      (state) => OwnedSubtree<bool>(
        owner: owner,
        builder: (shown) =>
            shown ? GitActionsControl(state: state) : const SizedBox.shrink(),
      ),
    );
    state.thread.sessionTitle.value = 'Before switching';
    await tester.pump();
    await tap(tester, find.byTooltip('Git action options'));
    await tap(tester, find.text('Commit'));
    await tester.tap(find.widgetWithText(PrimaryButton, 'Commit'));
    await tester.pump(const Duration(milliseconds: 300));
    git.out.add(progressOf(.hook, 'lint'));
    await tester.pump(const Duration(milliseconds: 300));
    expectOne(
      find.descendant(
        of: find.byType(Dialog),
        matching: find.textContaining('lint'),
      ),
    );
    owner.value = false;
    await tester.pump(const Duration(milliseconds: 300));
    expectNone(find.byType(Dialog));
    git.out.add(progressOf(.failed, 'pre-commit hook failed'));
    unawaited(git.out.close());
    await tester.pump(const Duration(milliseconds: 300));
    expect(
      state.notice.value?.text,
      allOf(contains('pre-commit hook failed'), contains('Before switching')),
    );
  });
}
