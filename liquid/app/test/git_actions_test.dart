import 'dart:async';
import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/checkout_pull_request.dart';
import 'package:liquid/src/agent/git_actions.dart';
import 'package:liquid/src/agent/pull_request_rows.dart';
import 'package:liquid/src/agent/session_menus.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/rust/api/git.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/workspace/markdown_view.dart';

import 'fake_backend.dart';
import 'focus_kit.dart';

class _ScriptedGit extends FakeGit {
  _ScriptedGit({super.status});

  int reads = 0;
  bool gated = false;
  final progress = StreamController<BridgeGitProgress>();

  @override
  Stream<BridgeGitProgress> run(
    BridgeGitAction action, {
    String? message,
    List<String>? files,
    bool featureBranch = false,
  }) => gated
      ? progress.stream
      : super.run(
          action,
          message: message,
          files: files,
          featureBranch: featureBranch,
        );

  @override
  Future<BridgePullRequestDetail> pullRequest(int number) {
    reads++;
    return super.pullRequest(number);
  }
}

BridgeBranchPullRequest prOf({
  int number = 7,
  String state = 'open',
  bool draft = false,
  String url = 'https://github.com/o/r/pull/7',
}) => BridgeBranchPullRequest(
  number: number,
  title: 'Add a feature',
  url: url,
  state: state,
  draft: draft,
  base: 'main',
);

BridgePullRequestDetail detailOf({
  String state = 'open',
  bool draft = false,
  bool conflicting = false,
  List<BridgePullRequestCheck> checks = const [],
  String checksState = 'none',
  String checksSummary = '',
  String? action,
  String body = '',
}) => BridgePullRequestDetail(
  number: 7,
  title: 'Add a feature',
  body: body,
  url: 'https://github.com/o/r/pull/7',
  state: state,
  draft: draft,
  base: 'main',
  head: 'feature',
  conflicting: conflicting,
  files: 1,
  added: 1,
  removed: 0,
  checks: checks,
  checksState: checksState,
  checksSummary: checksSummary,
  action: action,
  mergeMethod: 'squash',
  mergeMethods: const ['rebase', 'squash'],
  headSha: 'abc1234',
  editComment: false,
  fixPrompt: 'Fix the checks',
  resolvePrompt: 'Resolve the conflicts',
  actions: const [],
  updateMethods: const [],
  inlineComment: false,
  rangeComment: false,
  reply: false,
  resolve: false,
);

BridgePullRequestCheck checkOf(String name, String status, {String? url}) =>
    BridgePullRequestCheck(name: name, status: status, url: url);

_ScriptedGit _prGit(BridgePullRequestDetail detail, {bool draft = false}) =>
    _ScriptedGit(
      status: gitStatusOf(pullRequest: prOf(draft: draft)),
    )..detail = detail;

List<String> recordOpens() {
  final opened = <String>[];
  final original = runOpener;
  runOpener = (program, arguments) async {
    opened.add(arguments.single);
    return ProcessResult(0, 0, '', '');
  };
  addTearDown(() {
    runOpener = original;
  });
  return opened;
}

Future<void> press(WidgetTester tester, LogicalKeyboardKey key) async {
  await tester.sendKeyEvent(key);
  await tester.pumpAndSettle();
}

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

void main() {
  setUp(() {
    ChatMarkdown.read = (text) => plainMarkdown(text, true);
  });

  testWidgets(
    'an action on the default branch asks first: Abort runs nothing, Continue runs it there',
    (tester) async {
      final git = FakeGit(status: gitStatusOf(ahead: 1));
      final state = await pumpGit(tester, git);
      await tap(tester, find.text('Push'));
      expect(find.text('Push to default ref?'), findsOneWidget);
      expect(find.textContaining('on “main”'), findsOneWidget);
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
    expect(
      find.textContaining('Failed to prepare pull request thread.'),
      findsOneWidget,
    );
    expect(find.text('Checkout pull request'), findsOneWidget);
  });

  testWidgets('Merge asks first, then merges the shown head with the picked '
      'method', (tester) async {
    final git = _prGit(detailOf(action: 'merge'));
    final state = await pumpGit(tester, git);
    await tap(tester, find.text('Merge…'));
    expect(find.text('Merge pull request?'), findsOneWidget);
    expect(find.text('This merges #7 with Rebase and merge.'), findsOneWidget);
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
    expect(find.text('Merge…'), findsOneWidget);
  });

  testWidgets('a turn that starts before a pull request checkout is chosen '
      'checks nothing out', (tester) async {
    final git = _ScriptedGit(status: gitStatusOf());
    final state = await pumpCheckout(tester, git, reference: '42');
    state.thread.status.value = RunStatus.running;
    await tap(tester, find.widgetWithText(SecondaryButton, 'Local'));
    expect(git.calls, ['resolve 42']);
  });

  testWidgets(
    'Fix checks the pull request out in a worktree and opens the start page with the fix in the composer',
    (tester) async {
      final git = _prGit(
        detailOf(
          action: 'fix',
          checks: [checkOf('lint', 'failure')],
          checksState: 'failing',
        ),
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
