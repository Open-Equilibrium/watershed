import 'dart:async';
import 'dart:io';

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/pull_request_tab.dart' show PullRequestView;
import 'package:liquid/src/agent/session_menus.dart' show runOpener;
import 'package:liquid/src/rust/api/git.dart';
import 'package:liquid/src/rust/api/source.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/workspace/markdown_view.dart';
import 'package:liquid/src/workspace/repository_list.dart';
import 'package:liquid/src/workspace/repository_rows.dart';
import 'package:liquid/src/workspace/table_query.dart' show ChoiceMenu;
import 'package:liquid/src/workspace/workspace_state.dart';

import 'fake_backend.dart';
import 'focus_kit.dart';
import 'issues_page_test.dart' show detailOf, issueOf;
import 'repository_kit.dart';

const _root = '/work/watershed';

final _peek = find.byKey(const Key('repository peek'));

Finder _peekHeader(String text) => find.descendant(
  of: find.byKey(const Key('peek header')),
  matching: find.text(text),
);

Future<void> _hover(WidgetTester tester, String title) async {
  final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
  addTearDown(mouse.removePointer);
  await mouse.addPointer(location: Offset.zero);
  await mouse.moveTo(tester.getCenter(find.text(title)));
  await tester.pumpAndSettle();
}

String? get _focusLabel => FocusManager.instance.primaryFocus?.debugLabel;

void main() {
  late FakeGit git;
  late FakeGit hostGit;
  late FakeReads reads;
  late SessionState session;
  late WorkspaceState workspace;
  final opened = <String>[];

  setUp(() {
    git = FakeGit()
      ..listed = [
        prOf(212, 'Fix login timeout'),
        prOf(218, 'Rate limit headers'),
      ];
    hostGit = FakeGit();
    reads = FakeReads(git);
    opened.clear();
    ChatMarkdown.read = (text) => plainMarkdown(text, true);
    runOpener = (program, arguments) async {
      opened.add(arguments.single);
      return ProcessResult(0, 0, '', '');
    };
  });

  tearDown(() => runOpener = Process.run);

  Future<void> pump(
    WidgetTester tester, {
    BridgeSourceList list = BridgeSourceList.pullRequests,
    List<BridgeSourceTab>? tabs,
    RepositoryRow? peek,
    String? threadRoot,
    String? readThrough,
  }) async {
    await tester.binding.setSurfaceSize(const Size(1400, 900));
    final fake = repositoryWorkspace(tabs: tabs, readThrough: readThrough);
    workspace = WorkspaceState(fake);
    addTearDown(workspace.dispose);
    session = SessionState(FakeAgentHost(git: hostGit))
      ..chooseStartRoot(threadRoot);
    addTearDown(session.dispose);
    await pumpApp(
      tester,
      Scaffold(
        body: RepositoryListPage(
          state: workspace,
          open: OpenPage.repository(
            repositoryArea,
            repositorySource,
            list,
            peek: peek,
          ),
          session: session,
          reads: reads,
          onChangeRepository: () {},
          onRemoveSource: () {},
        ),
      ),
    );
    await tester.pumpAndSettle();
  }

  Future<void> press(WidgetTester tester, LogicalKeyboardKey key) async {
    await tester.sendKeyEvent(key);
    await tester.pumpAndSettle();
  }

  testWidgets('a click opens the pull request beside the list, which keeps '
      'Title, # and the sorted column', (tester) async {
    await pump(tester);
    await tester.tap(find.text('Fix login timeout'));
    await tester.pumpAndSettle();
    expect(_peek, findsOneWidget);
    expect(_peekHeader('#212'), findsOne);
    final list = find.byKey(const Key('repository list'));
    expect(find.descendant(of: list, matching: find.text('Title')), findsOne);
    expect(find.descendant(of: list, matching: find.text('#')), findsOne);
    expect(find.descendant(of: list, matching: find.text('Updated')), findsOne);
    expect(
      find.descendant(of: list, matching: find.text('Review')),
      findsNothing,
    );
    expect(
      find.descendant(of: list, matching: find.text('Checks')),
      findsNothing,
    );
  });

  testWidgets('a list opened for one of its rows opens that row in the peek', (
    tester,
  ) async {
    await pump(tester, peek: PullRequestRow(prOf(218, 'Rate limit headers')));
    expect(_peekHeader('#218'), findsOne);
  });

  testWidgets('a closed peek stays closed when the sidebar refreshes a list '
      'opened for that row', (tester) async {
    await pump(tester, peek: PullRequestRow(prOf(218, 'Rate limit headers')));
    await tester.tap(find.byTooltip('Close'));
    await tester.pumpAndSettle();
    workspace.reread(repositorySource);
    await tester.pumpAndSettle();
    expect(_peek, findsNothing);
  });

  testWidgets('a GitLab thread open beside the list still says pull request '
      'for the GitHub Source’s rows', (tester) async {
    hostGit = FakeGit(status: gitStatusOf(provider: 'gitlab'));
    await pump(tester, threadRoot: '/work/other');
    expect(session.thread.git.value.status.value?.provider, 'gitlab');
    await tester.tap(find.text('Fix login timeout'));
    await tester.pumpAndSettle();
    expect(find.bySemanticsLabel('More pull request actions'), findsOne);
  });

  for (final (from, open) in [
    (
      'a row menu',
      (WidgetTester tester) async {
        await _hover(tester, 'Rate limit headers');
        await tap(tester, find.byKey(const Key('row menu 218')));
        await tap(tester, find.text('Fix findings'));
      },
    ),
    (
      'the peek',
      (WidgetTester tester) async {
        await tap(tester, find.text('Rate limit headers'));
        await tap(tester, find.byKey(const Key('pull request menu')));
        await tap(tester, find.text('Fix findings in a thread'));
      },
    ),
  ]) {
    testWidgets('Fix findings from $from starts the thread on the host the '
        'Source is read through', (tester) async {
      git
        ..listed = [prOf(218, 'Rate limit headers', checksState: 'failing')]
        ..detail = pullRequestDetailOf(
          number: 218,
          checks: const [
            BridgePullRequestCheck(name: 'lint', status: 'failure'),
          ],
        );
      await pump(tester, readThrough: 'env-build');
      await session.loadStart();
      await session.openThread('thread-1', root: _root);
      await tester.pumpAndSettle();
      expect(session.thread.session, isNotNull);
      await open(tester);
      expect(git.calls, contains('pr worktree ${git.detail!.url}'));
      expect(
        (session.thread.startAddress, session.thread.startRoot.value),
        ('env-build', _root),
      );
    });
  }

  testWidgets('Fix findings in a row menu waits for failing checks or '
      'requested changes', (tester) async {
    git.listed = [
      prOf(212, 'Fix login timeout'),
      prOf(218, 'Rate limit headers', checksState: 'failing'),
    ];
    await pump(tester);
    final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
    addTearDown(mouse.removePointer);
    await mouse.addPointer(location: Offset.zero);
    Future<double> fixIn(String title, String number) async {
      await mouse.moveTo(tester.getCenter(find.text(title)));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(Key('row menu $number')));
      await tester.pumpAndSettle();
      final opacity = tester
          .widget<Opacity>(
            find
                .ancestor(
                  of: find.text('Fix findings'),
                  matching: find.byType(Opacity),
                )
                .first,
          )
          .opacity;
      await tester.sendKeyEvent(LogicalKeyboardKey.escape);
      await tester.pumpAndSettle();
      return opacity;
    }

    expect(await fixIn('Fix login timeout', '212'), lessThan(1));
    expect(await fixIn('Rate limit headers', '218'), 1);
  });

  testWidgets('↓ moves the peek to the next row and focus stays on the row', (
    tester,
  ) async {
    await pump(tester);
    await tester.tap(find.text('Fix login timeout'));
    await tester.pumpAndSettle();
    await press(tester, LogicalKeyboardKey.arrowDown);
    expect(_peekHeader('#218'), findsOne);
    expect(_focusLabel, 'repository grid');
  });

  testWidgets('moving the peek reuses the checkout the list read through', (
    tester,
  ) async {
    await pump(tester);
    await tester.tap(find.text('Fix login timeout'));
    await tester.pumpAndSettle();
    final checked = reads.checkedAt.length;
    await press(tester, LogicalKeyboardKey.arrowDown);
    await press(tester, LogicalKeyboardKey.arrowUp);
    expect(reads.checkedAt, hasLength(checked));
  });

  testWidgets('hiding a column keeps the peek open and reads nothing', (
    tester,
  ) async {
    await pump(tester);
    await tester.tap(find.text('Fix login timeout'));
    await tester.pumpAndSettle();
    final listed = git.calls.where((call) => call.startsWith('list')).length;
    await tester.tap(find.text('Columns'));
    await tester.pumpAndSettle();
    await tester.tap(
      find.descendant(
        of: find.byType(ChoiceMenu),
        matching: find.text('Checks'),
      ),
    );
    await tester.pumpAndSettle();
    expect(_peek, findsOne);
    expect(
      git.calls.where((call) => call.startsWith('list')),
      hasLength(listed),
    );
  });

  testWidgets('esc closes the peek and returns focus to its row', (
    tester,
  ) async {
    await pump(tester);
    await tester.tap(find.text('Fix login timeout'));
    await tester.pumpAndSettle();
    await press(tester, LogicalKeyboardKey.escape);
    expect(_peek, findsNothing);
    expect(_focusLabel, 'repository grid');
    await press(tester, LogicalKeyboardKey.arrowDown);
    await press(tester, LogicalKeyboardKey.enter);
    expect(_peekHeader('#218'), findsOne);
  });

  testWidgets('a comment typed in the peek gets ⏎, the arrows and esc', (
    tester,
  ) async {
    final csv = issueOf(number: 97, title: 'CSV export breaks on commas');
    git
      ..issueListing = BridgeIssueListing(
        issues: [csv],
        problems: const [],
        projects: const [],
        scopes: const [],
        trackers: const [],
        nextCursors: const [],
      )
      ..issueDetails['97'] = detailOf(summary: csv);
    await pump(
      tester,
      list: BridgeSourceList.issues,
      tabs: [sourceTabOf('all', BridgeSourceList.issues, 'All')],
    );
    await tester.tap(find.text('CSV export breaks on commas'));
    await tester.pumpAndSettle();
    final field = find.byKey(const Key('issue comment'));
    await tester.ensureVisible(field);
    await tester.enterText(field, 'one\ntwo');
    await tester.pumpAndSettle();
    final typed = tester.widget<TextField>(field).controller!;
    expect(await tester.sendKeyEvent(LogicalKeyboardKey.enter), isFalse);
    await press(tester, LogicalKeyboardKey.arrowUp);
    expect(typed.selection.extentOffset, lessThan(4));
    await press(tester, LogicalKeyboardKey.arrowDown);
    expect(typed.selection.extentOffset, greaterThan(3));
    await press(tester, LogicalKeyboardKey.escape);
    expect(_peek, findsOne);
    expect(typed.text, 'one\ntwo');
  });

  testWidgets('⏎ activates a focused toolbar button beside an open peek', (
    tester,
  ) async {
    await pump(tester);
    await tester.tap(find.text('Fix login timeout'));
    await tester.pumpAndSettle();
    await tabTo(tester, find.byKey(const Key('refresh')));
    final calls = git.calls.length;
    await press(tester, LogicalKeyboardKey.enter);
    expect(git.calls.skip(calls), contains('list open all'));
  });

  testWidgets('esc closes the peek while the peek has focus', (tester) async {
    await pump(tester);
    await tester.tap(find.text('Fix login timeout'));
    await tester.pumpAndSettle();
    await press(tester, LogicalKeyboardKey.f6);
    await press(tester, LogicalKeyboardKey.tab);
    expect(_focusLabel, isNot('repository grid'));
    await press(tester, LogicalKeyboardKey.escape);
    expect(_peek, findsNothing);
    expect(_focusLabel, 'repository grid');
  });

  testWidgets('a refresh keeps the pull request and its tab on screen until '
      'the new read arrives', (tester) async {
    await pump(tester);
    await tester.tap(find.text('Fix login timeout'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Timeline'));
    await tester.pumpAndSettle();
    final view = tester.state(find.byType(PullRequestView));
    final read = git.gates['pullRequest'] = Completer<void>();
    git.detail = pullRequestDetailOf(number: 212, title: 'Fix login timeouts');
    await tester.tap(find.byKey(const Key('pull request menu')));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Refresh'));
    await tester.pumpAndSettle();
    expect(tester.state(find.byType(PullRequestView)), same(view));
    read.complete();
    await tester.pumpAndSettle();
    expect(tester.state(find.byType(PullRequestView)), same(view));
    expect(
      tester.widget<PullRequestView>(find.byType(PullRequestView)).detail,
      git.detail,
    );
  });

  testWidgets('a refresh that fails keeps the pull request and says why', (
    tester,
  ) async {
    await pump(tester);
    await tester.tap(find.text('Fix login timeout'));
    await tester.pumpAndSettle();
    git.failures['pullRequest'] = StateError('GitHub is down');
    await tester.tap(find.byKey(const Key('pull request menu')));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Refresh'));
    await tester.pumpAndSettle();
    expect(find.byType(PullRequestView), findsOne);
    expect(session.notices.value.last.text, contains('GitHub is down'));
  });

  testWidgets('F6 moves focus between the list and the peek', (tester) async {
    await pump(tester);
    await tester.tap(find.text('Fix login timeout'));
    await tester.pumpAndSettle();
    await press(tester, LogicalKeyboardKey.f6);
    expect(_focusLabel, 'repository peek');
    await press(tester, LogicalKeyboardKey.f6);
    expect(_focusLabel, 'repository grid');
  });

  testWidgets('⌘⏎ and ⌘-click open the row on GitHub', (tester) async {
    await pump(tester);
    await tester.tap(find.text('Fix login timeout'));
    await tester.pumpAndSettle();
    await tester.sendKeyDownEvent(LogicalKeyboardKey.metaLeft);
    await press(tester, LogicalKeyboardKey.enter);
    await tester.tap(find.text('Rate limit headers'));
    await tester.pumpAndSettle();
    await tester.sendKeyUpEvent(LogicalKeyboardKey.metaLeft);
    expect(opened, [
      'https://github.com/Open-Equilibrium/watershed/pull/212',
      'https://github.com/Open-Equilibrium/watershed/pull/218',
    ]);
  });

  testWidgets('Expand shows the peek at full width and hides the list', (
    tester,
  ) async {
    await pump(tester);
    await tester.tap(find.text('Fix login timeout'));
    await tester.pumpAndSettle();
    await tester.tap(find.byTooltip('Expand'));
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('repository list')), findsNothing);
    expect(_peek, findsOneWidget);
  });

  testWidgets('⏎ on a branch opens its pull request; a branch without one '
      'opens its menu', (tester) async {
    git.remoteBranchList = [
      const BridgeRemoteBranch(
        name: 'main',
        shown: 'main',
        remote: 'origin',
        default_: true,
      ),
      BridgeRemoteBranch(
        name: 'feat/rate-limit-headers',
        shown: 'feat/rate-limit-headers',
        remote: 'origin',
        default_: false,
        pullRequest: prOf(218, 'Rate limit headers'),
      ),
    ];
    await pump(
      tester,
      list: BridgeSourceList.branches,
      tabs: [sourceTabOf('all', BridgeSourceList.branches, 'All')],
    );
    await tester.tap(find.text('feat/rate-limit-headers'));
    await tester.pumpAndSettle();
    expect(_peekHeader('#218'), findsOne);
    await tester.tap(find.text('main').first);
    await tester.pumpAndSettle();
    expect(find.text('Start thread on this branch'), findsOne);
  });

  testWidgets('Start thread on an issue opens its project’s start page with '
      'From issue set', (tester) async {
    final csv = issueOf(number: 97, title: 'CSV export breaks on commas');
    git.issueListing = BridgeIssueListing(
      issues: [csv],
      problems: const [],
      projects: const [],
      scopes: const [],
      trackers: const [],
      nextCursors: const [],
    );
    hostGit.issueDetails['97'] = detailOf(summary: csv);
    await pump(
      tester,
      list: BridgeSourceList.issues,
      tabs: [sourceTabOf('all', BridgeSourceList.issues, 'All')],
    );
    await _hover(tester, 'CSV export breaks on commas');
    await tester.tap(find.byKey(const Key('row menu 97')));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Start thread from this issue'));
    await tester.pumpAndSettle();
    expect(session.thread.draft, isTrue);
    expect(session.thread.startRoot.value, _root);
    expect(session.thread.issue.value?.detail.summary.reference.key, '97');
  });

  testWidgets('Start thread on a branch starts a new worktree from the listed '
      'remote branch', (tester) async {
    git.remoteBranchList = const [
      BridgeRemoteBranch(
        name: 'feature',
        shown: 'feature',
        remote: 'upstream',
        default_: false,
      ),
    ];
    await pump(
      tester,
      list: BridgeSourceList.branches,
      tabs: [sourceTabOf('all', BridgeSourceList.branches, 'All')],
    );
    session.thread.newWorktree.value = false;
    await tester.tap(find.text('feature'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Start thread on this branch'));
    await tester.pumpAndSettle();
    expect(session.thread.startRoot.value, _root);
    expect(session.thread.newWorktree.value, isTrue);
    expect(session.thread.base.value, 'upstream/feature');
  });

  testWidgets('Checkout… on a pull request uses the reading host’s checkout', (
    tester,
  ) async {
    await pump(tester);
    await _hover(tester, 'Fix login timeout');
    await tester.tap(find.byKey(const Key('row menu 212')));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Checkout…'));
    await tester.pump(const Duration(milliseconds: 500));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Local'));
    await tester.pumpAndSettle();
    expect(
      git.calls,
      contains(
        'check out https://github.com/Open-Equilibrium/watershed/pull/212 '
        'worktree=false',
      ),
    );
    expect(
      hostGit.calls.where((call) => call.startsWith('check out')),
      isEmpty,
    );
  });
}
