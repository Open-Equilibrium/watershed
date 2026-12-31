import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/checkout_pull_request.dart';
import 'package:liquid/src/agent/git_actions.dart';
import 'package:liquid/src/agent/publish_dialog.dart';
import 'package:liquid/src/agent/pull_request_rows.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/rust/api/git.dart';
import 'package:liquid/src/rust/third_party/meta_harness_core.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/workspace/markdown_view.dart';

import 'fake_backend.dart';
import 'focus_kit.dart';

FakeGit _prGit(String action, {List<PullRequestCheck> checks = const []}) =>
    FakeGit(
        status: gitStatusOf(
          pullRequest: const BranchPullRequest(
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

  testWidgets('a publish that fails after its dialog is gone says so', (
    tester,
  ) async {
    final git = FakeGit();
    final state = await pumpIn(
      tester,
      git,
      (state) => Builder(
        builder: (context) => TextButton(
          onPressed: () => showPublishDialog(context, state, git),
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
    running.complete();
    await tester.pumpAndSettle();
    expect(state.notice.value?.text, 'Publish failed. Exception: offline');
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
    state.pullRequest.removeListener(shown);
    await tester.pump(pullRequestInterval(first.checks));
    expect(state.pullRequest.value, same(first));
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
}
