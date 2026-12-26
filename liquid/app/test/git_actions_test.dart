import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/checkout_pull_request.dart';
import 'package:liquid/src/agent/git_actions.dart';
import 'package:liquid/src/agent/publish_dialog.dart';
import 'package:liquid/src/agent/pull_request_rows.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/owned_subtree.dart';
import 'package:liquid/src/rust/api/git.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/workspace/markdown_view.dart';

import 'fake_backend.dart';
import 'focus_kit.dart';
import 'shared_state.dart';

FakeGit _prGit(
  String action, {
  List<BridgePullRequestCheck> checks = const [],
}) =>
    FakeGit(
        status: gitStatusOf(
          pullRequest: const BridgeBranchPullRequest(
            number: 7,
            title: 'Add a feature',
            url: 'https://github.com/o/r/pull/7',
            state: 'open',
            draft: false,
            base: 'main',
          ),
        ),
      )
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
}) async {
  final state = await pumpIn(
    tester,
    git,
    (state) => Builder(
      builder: (context) => TextButton(
        onPressed: () => showCheckoutPullRequestDialog(
          context,
          state,
          gitStatusOf(),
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
    giveBackAfterTest();
    ChatMarkdown.read = (text) => plainMarkdown(text, true);
  });

  testWidgets('a checkout that ends after another agent host took the address '
      'starts nothing there', (tester) async {
    final git = _SlowCheckout();
    final state = await pumpCheckout(tester, git, reference: '42');
    final home = state.thread.key.environment;
    await tap(tester, find.text('Worktree'));
    expect(git.calls, contains('check out 42 worktree=true'));
    final other = FakeAgentHost()..environment = 'other-env';
    await state.addHost(null, other);
    await tester.pumpAndSettle();
    git.done.complete();
    await tester.pumpAndSettle();
    expect(state.thread.worktree.value, '/worktrees/feature');
    expect(state.thread.key.environment, home);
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
      await tap(tester, find.text('Push to main'));
      expect(git.calls, [
        'run commitPush message=null files=null feature=false',
      ]);
      await state.dispose();
    },
  );

  testWidgets(
    'publishing requires a repository, defaults to private and lets a failed request retry',
    (tester) async {
      final git = FakeGit(status: gitStatusOf(remote: false, upstream: false));
      await pumpGit(tester, git);
      await tap(tester, find.text('Publish repository'));
      expectOne(find.text('Only invited people'));
      final field = find.byType(TextField);
      await tester.enterText(field, 'owner/');
      await tap(tester, find.text('Publish'));
      expect(git.calls, isEmpty);
      await tester.enterText(field, ' owner/repo ');
      await tester.pumpAndSettle();
      git.failures['publish'] = StateError('offline');
      await tap(tester, find.text('Publish'));
      expectOne(find.textContaining('Publish failed.'));
      await tap(tester, find.text('Public'));
      expectOne(find.text('Anyone on the web'));
      await tap(tester, find.text('Publish'));
      expect(git.calls, ['publish github owner/repo public=true']);
      expectOne(find.text('Repository published'));
      await tap(tester, find.text('Done'));
      expectNone(find.text('Repository published'));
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
    expectOne(find.textContaining('Failed to prepare pull request thread.'));
    expectOne(find.text('Checkout pull request'));
  });

  testWidgets('Merge asks first, then merges the shown head with the picked '
      'method', (tester) async {
    final git = _prGit('merge');
    final state = await pumpGit(tester, git);
    await tap(tester, find.text('Merge…'));
    expectOne(find.text('Merge pull request?'));
    expectOne(find.text('This merges #7 with Rebase and merge.'));
    await tap(tester, find.text('Cancel'));
    expect(git.calls, isEmpty);
    await tap(tester, find.text('Merge…'));
    await tap(tester, find.widgetWithText(PrimaryButton, 'Merge'));
    expect(git.calls, ['pr 7 merge merge=rebase head=abc1234']);

    git.failures['runPullRequestAction'] = Exception('host refused');
    await tap(tester, find.text('Merge…'));
    await tap(tester, find.widgetWithText(PrimaryButton, 'Merge'));
    expect(
      state.notice.value?.text,
      'Could not merge this pull request. Exception: host refused',
    );
    expectOne(find.text('Merge…'));
  });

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
        checks: const [BridgePullRequestCheck(name: 'lint', status: 'failure')],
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

  group('from a thread of another host and project', () {
    Future<(SessionState, FakeGit)> openRemote(
      WidgetTester tester,
      Widget Function(SessionState state) body,
    ) async {
      final git = _prGit(
        'fix',
        checks: const [BridgePullRequestCheck(name: 'lint', status: 'failure')],
      );
      final state = await pumpIn(
        tester,
        FakeGit(),
        (state) => ListenableBuilder(
          listenable: state.current,
          builder: (context, _) => body(state),
        ),
      );
      final remote = FakeAgentHost(git: git)
        ..environment = 'env-remote'
        ..session.gitBackend = git;
      await state.addHost('remote', remote);
      await state.openThread('thread-1', address: 'remote', root: '/work/site');
      await tester.pumpAndSettle();
      return (state, git);
    }

    testWidgets('Fix starts the new thread in that project on that host', (
      tester,
    ) async {
      final (state, git) = await openRemote(
        tester,
        (state) => PullRequestRows(state: state, onOpen: () {}),
      );
      await tap(tester, find.text('Fix'));
      expect(git.calls, ['pr worktree https://github.com/o/r/pull/7']);
      expect(
        (state.thread.startAddress, state.thread.startRoot.value),
        ('remote', '/work/site'),
      );
      expect(state.thread.worktree.value, '/worktrees/pr');
    });

    testWidgets('a checkout that fails stays in the thread, and one that '
        'works starts the new thread in that project on that host', (
      tester,
    ) async {
      final (state, git) = await openRemote(
        tester,
        (state) => Builder(
          builder: (context) => TextButton(
            onPressed: () => showCheckoutPullRequestDialog(
              context,
              state,
              gitStatusOf(),
              reference: '42',
            ),
            child: const Text('Open'),
          ),
        ),
      );
      final thread = state.thread;
      await tap(tester, find.text('Open'));
      await tester.pump(const Duration(milliseconds: 450));
      await tester.pumpAndSettle();
      git.failures['checkOutPullRequest'] = Exception('locked');
      final local = find.widgetWithText(SecondaryButton, 'Local');
      await tap(tester, local);
      expectOne(find.textContaining('Failed to prepare pull request thread.'));
      expect(state.thread, same(thread));
      await tap(tester, local);
      expect(git.calls, ['resolve 42', 'check out 42 worktree=false']);
      expect(
        (state.thread.startAddress, state.thread.startRoot.value),
        ('remote', '/work/site'),
      );
      expectNone(find.text('Checkout pull request'));
    });
  });

  testWidgets('a publish or a checkout that fails after its thread was left '
      'says so', (tester) async {
    final git = FakeGit(status: gitStatusOf(remote: false, upstream: false));
    final state = SessionState(
      FakeAgentHost(session: FakeSession()..gitBackend = git),
    );
    addTearDown(state.dispose);
    await state.loadStart();
    await state.openThread('thread-1', root: acmeRoot);
    await pumpApp(
      tester,
      Scaffold(
        body: OwnedSubtree(
          owner: state.current,
          builder: (thread) => Builder(
            builder: (context) => Column(
              children: [
                TextButton(
                  onPressed: () => showPublishDialog(
                    context,
                    state,
                    thread.git.value.backend,
                  ),
                  child: const Text('Open publish'),
                ),
                TextButton(
                  onPressed: () => showCheckoutPullRequestDialog(
                    context,
                    state,
                    gitStatusOf(),
                    reference: '42',
                  ),
                  child: const Text('Open checkout'),
                ),
              ],
            ),
          ),
        ),
      ),
    );
    Future<void> failAfterLeaving(String call, Finder button) async {
      final running = git.gates[call] = Completer<void>();
      git.failures[call] = Exception('offline');
      await tester.tap(button);
      await tester.pump();
      state.newSession();
      await tester.pumpAndSettle();
      expectNone(button);
      running.complete();
      await tester.pumpAndSettle();
    }

    await tap(tester, find.text('Open publish'));
    await tester.enterText(find.byType(TextField).last, 'owner/repo');
    await tester.pumpAndSettle();
    await failAfterLeaving('publish', find.text('Publish'));
    await state.openThread('thread-1', root: acmeRoot);
    await tester.pumpAndSettle();
    await tap(tester, find.text('Open checkout'));
    await tester.pump(const Duration(milliseconds: 450));
    await tester.pumpAndSettle();
    await failAfterLeaving(
      'checkOutPullRequest',
      find.widgetWithText(SecondaryButton, 'Local'),
    );
    expect(state.notices.value.map((notice) => notice.text), [
      'Publish failed. Exception: offline',
      'Failed to prepare pull request thread. Exception: offline',
    ]);
  });
}
