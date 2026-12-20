import 'dart:io';

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/session_menus.dart' show runOpener;
import 'package:liquid/src/diff/diff_panel.dart' show DiffPanel;
import 'package:liquid/src/rust/api/git.dart';
import 'package:liquid/src/rust/api/source.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/workspace/repository_list.dart';
import 'package:liquid/src/workspace/repository_rows.dart';
import 'package:liquid/src/workspace/table_query.dart' show ChoiceMenu;
import 'package:liquid/src/workspace/workspace_state.dart';

import 'fake_backend.dart';
import 'fake_workspace.dart';
import 'focus_kit.dart';
import 'issues_page_test.dart' show detailOf, issueOf;
import 'repository_list_test.dart' show FakeReads;

const _area = 'area-1';
const _sourceId = 'source-1';
const _root = '/work/watershed';
const _repository = BridgeSourceRepository(
  owner: 'Open-Equilibrium',
  name: 'watershed',
);

BridgeSourceTab _tab(
  String id,
  BridgeSourceList list,
  String name, [
  List<(String, String)> filters = const [],
]) => BridgeSourceTab(
  id: id,
  list: list,
  name: name,
  setup: BridgeSourceTabSetup(
    filters: [
      for (final (field, value) in filters)
        BridgeSourceFilter(field: field, value: value),
    ],
    hidden: const [],
    order: const [],
  ),
);

BridgePullRequestSummary _pr(int number, String title) =>
    BridgePullRequestSummary(
      number: number,
      title: title,
      url: 'https://github.com/Open-Equilibrium/watershed/pull/$number',
      state: 'open',
      draft: false,
      base: 'main',
      head: 'branch-$number',
      author: 'octo',
      updated: '2026-11-16T10:00:00.000Z',
      checksState: 'passing',
      reviewDecision: 'approved',
    );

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
        _pr(212, 'Fix login timeout'),
        _pr(218, 'Rate limit headers'),
      ];
    hostGit = FakeGit();
    reads = FakeReads(git);
    opened.clear();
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
  }) async {
    await tester.binding.setSurfaceSize(const Size(1400, 900));
    final fake = FakeWorkspace()
      ..sourceList[_area] = const [
        BridgeSource(
          id: _sourceId,
          name: 'watershed',
          kind: BridgeSourceKind.repository,
          repository: _repository,
          protected: false,
        ),
      ]
      ..sourceTabList[_sourceId] =
          tabs ??
          [
            _tab('open', BridgeSourceList.pullRequests, 'Open', [
              ('state', 'open'),
            ]),
          ];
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
          open: OpenPage.repository(_area, _sourceId, list, peek: peek),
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
    await pump(tester, peek: PullRequestRow(_pr(218, 'Rate limit headers')));
    expect(_peekHeader('#218'), findsOne);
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

  testWidgets('Fix findings in a row menu waits for failing checks or '
      'requested changes', (tester) async {
    git.listed = [
      _pr(212, 'Fix login timeout'),
      BridgePullRequestSummary(
        number: 218,
        title: 'Rate limit headers',
        url: 'https://github.com/Open-Equilibrium/watershed/pull/218',
        state: 'open',
        draft: false,
        base: 'main',
        head: 'branch-218',
        author: 'octo',
        updated: '2026-11-16T10:00:00.000Z',
        checksState: 'failing',
        reviewDecision: 'approved',
      ),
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

  testWidgets('the peek is as wide as Messages’ right panel', (tester) async {
    await pump(tester);
    await tester.tap(find.text('Fix login timeout'));
    await tester.pumpAndSettle();
    expect(tester.getSize(_peek).width, DiffPanel.defaultWidth);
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
        pullRequest: _pr(218, 'Rate limit headers'),
      ),
    ];
    await pump(
      tester,
      list: BridgeSourceList.branches,
      tabs: [_tab('all', BridgeSourceList.branches, 'All')],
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
      tabs: [_tab('all', BridgeSourceList.issues, 'All')],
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
