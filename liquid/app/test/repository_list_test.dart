import 'dart:async';

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/issue_views.dart';
import 'package:liquid/src/agent/pull_request_checks.dart';
import 'package:liquid/src/rust/api/git.dart';
import 'package:liquid/src/rust/api/github.dart';
import 'package:liquid/src/rust/api/source.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/theme/tokens.g.dart';
import 'package:liquid/src/workspace/repository_columns.dart';
import 'package:liquid/src/workspace/repository_rows.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'fake_backend.dart';
import 'fake_workspace.dart';
import 'repository_kit.dart';

List<BridgeSourceTab> _pullTabs() => [
  sourceTabOf('open', BridgeSourceList.pullRequests, 'Open', [
    ('state', 'open'),
  ]),
  sourceTabOf('reviewing', BridgeSourceList.pullRequests, 'Reviewing', [
    ('involvement', 'reviewing'),
  ]),
  sourceTabOf('closed', BridgeSourceList.pullRequests, 'Closed', [
    ('state', 'closed'),
  ]),
];

BridgeIssueSummary _issue(
  int number,
  String title, {
  List<String> labels = const [],
  List<String> assignees = const [],
}) => BridgeIssueSummary(
  reference: BridgeIssueRef(
    projectId: '/work/watershed',
    tracker: 'github',
    host: 'github.com',
    scope: 'Open-Equilibrium/watershed',
    key: '$number',
  ),
  projectTitle: 'watershed',
  displayKey: '#$number',
  title: title,
  url: 'https://github.com/Open-Equilibrium/watershed/issues/$number',
  state: 'open',
  stateName: 'Open',
  author: 'octo',
  updated: '2026-11-16T10:00:00.000Z',
  labels: labels,
  assignees: assignees,
  comments: 0,
);

List<BridgeSourceTab> _issueTabs() => [
  sourceTabOf('open', BridgeSourceList.issues, 'Open', [('state', 'open')]),
  sourceTabOf('assigned', BridgeSourceList.issues, 'Assigned to me', [
    ('involvement', 'assigned'),
  ]),
];

class _Harness {
  _Harness(this.tester, this.git, this.reads);

  final WidgetTester tester;
  final FakeGit git;
  final FakeReads reads;
  late final FakeWorkspace fake;
  late final WorkspaceState workspace;

  Future<void> mount({
    BridgeSourceList list = BridgeSourceList.pullRequests,
    List<BridgeSourceTab>? tabs,
    String? readThrough,
  }) async {
    fake = repositoryWorkspace(
      tabs: tabs ?? _pullTabs(),
      readThrough: readThrough,
    );
    workspace = WorkspaceState(fake);
    addTearDown(workspace.dispose);
    final session = SessionState(FakeAgentHost());
    addTearDown(session.dispose);
    await mountRepositoryList(
      tester,
      workspace,
      session: session,
      reads: reads,
      open: OpenPage.repository(repositoryArea, repositorySource, list),
    );
  }

  Future<void> unmount() async {
    await tester.pumpWidget(const SizedBox());
    await tester.pump();
  }

  Future<void> refresh() async {
    await tester.tap(find.byKey(const Key('refresh')));
    await tester.pumpAndSettle();
  }

  int get reads_ => git.calls.where((call) => call.startsWith('list')).length;
}

void main() {
  late FakeGit git;
  late FakeReads reads;

  setUp(() {
    git = FakeGit();
    reads = FakeReads(git);
    git.listed = [
      prOf(212, 'Fix login timeout'),
      prOf(218, 'Rate limit headers'),
    ];
  });

  _Harness harness(WidgetTester tester) => _Harness(tester, git, reads);

  testWidgets('a View tab’s filters are the query the checkout receives', (
    tester,
  ) async {
    final h = harness(tester);
    await h.mount();
    expect(git.calls.last, 'list open all');
    await tester.tap(find.text('Reviewing'));
    await tester.pumpAndSettle();
    expect(git.calls.last, 'list open reviewing');
    await tester.tap(find.text('Closed'));
    await tester.pumpAndSettle();
    expect(git.calls.last, 'list closed all');
    await h.unmount();
  });

  testWidgets('a refresh keeps the rows on screen and offers the new ones '
      'above them, without moving the focused row', (tester) async {
    final h = harness(tester);
    await h.mount();
    await tester.tap(find.text('Fix login timeout'));
    await tester.pumpAndSettle();
    final before = tester.getTopLeft(find.byKey(const Key('row 212')));
    git.listed = [
      prOf(215, 'Add CSV export'),
      prOf(212, 'Fix login timeout'),
      prOf(218, 'Rate limit headers'),
    ];
    await h.refresh();
    expect(find.text('Add CSV export'), findsNothing);
    expect(find.text('1 new pull request'), findsOneWidget);
    expect(tester.getTopLeft(find.byKey(const Key('row 212'))), before);
    await tester.tap(find.text('1 new pull request'));
    await tester.pumpAndSettle();
    expect(find.text('Add CSV export'), findsOneWidget);
    expect(find.text('1 new pull request'), findsNothing);
    await h.unmount();
  });

  testWidgets('a signed-out host shows its fix and keeps the rows read', (
    tester,
  ) async {
    git.listReason = BridgeReadProblem.signedOut;
    final h = harness(tester);
    await h.mount();
    expect(
      find.textContaining('GitHub is not signed in on This Mac'),
      findsOneWidget,
    );
    expect(find.text('gh auth login'), findsOneWidget);
    expect(find.text('Check again'), findsOneWidget);
    await h.unmount();
  });

  testWidgets('a missing GitHub CLI says how to install it on that host', (
    tester,
  ) async {
    git.listReason = BridgeReadProblem.cliMissing;
    reads.status = const BridgeGitHubStatus(
      state: BridgeGitHubState.cliMissing,
    );
    final h = harness(tester);
    await h.mount();
    expect(
      find.text('Install the GitHub CLI (gh) on This Mac'),
      findsOneWidget,
    );
    expect(find.text('Check again'), findsOneWidget);
    await h.unmount();
  });

  testWidgets('an undetermined GitHub state is never reported as signed out', (
    tester,
  ) async {
    git.listReason = BridgeReadProblem.other;
    git.listProblems = ['GitHub answered in a form Meta-Harness does not know'];
    reads.status = const BridgeGitHubStatus(state: BridgeGitHubState.unknown);
    final h = harness(tester);
    await h.mount();
    expect(
      find.text('Can’t tell if GitHub is signed in on This Mac.'),
      findsOneWidget,
    );
    expect(find.textContaining('not signed in'), findsNothing);
    await h.unmount();
  });

  testWidgets('a rate limit dims Refresh and names no reset time', (
    tester,
  ) async {
    git.listReason = BridgeReadProblem.rateLimited;
    final h = harness(tester);
    await h.mount();
    expect(find.textContaining('rate limit'), findsOneWidget);
    expect(find.textContaining('UTC'), findsNothing);
    final before = h.reads_;
    await h.refresh();
    expect(h.reads_, before);
    await h.unmount();
  });

  testWidgets('a repository that is gone or not visible clears its rows', (
    tester,
  ) async {
    final h = harness(tester);
    await h.mount();
    expect(find.text('Fix login timeout'), findsOneWidget);
    git.listed = [];
    git.listReason = BridgeReadProblem.notFound;
    await h.refresh();
    expect(find.text('Fix login timeout'), findsNothing);
    expect(find.text('Not found or no access'), findsOneWidget);
    expect(find.text('Change repository…'), findsOneWidget);
    expect(find.text('Remove Source…'), findsOneWidget);
    await h.unmount();
  });

  testWidgets('an Issues list that is gone or not visible says so too', (
    tester,
  ) async {
    git.issueListing = const BridgeIssueListing(
      issues: [],
      problems: ['owner/repo: HTTP 404'],
      projects: [],
      scopes: [],
      trackers: [],
      nextCursors: [],
      reason: BridgeReadProblem.notFound,
    );
    final h = harness(tester);
    await h.mount(list: BridgeSourceList.issues, tabs: _issueTabs());
    expect(find.text('Not found or no access'), findsOneWidget);
    await h.unmount();
  });

  testWidgets('a repository that is gone drops the rows of every View tab of '
      'its Source', (tester) async {
    final h = harness(tester);
    await h.mount();
    await tester.tap(find.text('Reviewing'));
    await tester.pumpAndSettle();
    git.listed = [];
    git.listReason = BridgeReadProblem.notFound;
    await h.refresh();
    expect(find.text('Not found or no access'), findsOneWidget);
    expect(
      h.workspace.repositoryLists.of('source-1/pullRequests/open').rows,
      isEmpty,
    );
    await h.unmount();
  });

  testWidgets('an unreachable host keeps what it read and offers a retry', (
    tester,
  ) async {
    final h = harness(tester);
    await h.mount();
    git.listReason = BridgeReadProblem.unreachable;
    await h.refresh();
    expect(find.text('Fix login timeout'), findsOneWidget);
    expect(find.textContaining('Can’t reach This Mac'), findsOneWidget);
    expect(find.text('Retry'), findsOneWidget);
    await h.unmount();
  });

  testWidgets('GitHub’s own message in a notice can be selected to copy it', (
    tester,
  ) async {
    git.listReason = BridgeReadProblem.other;
    git.listProblems = ['HTTP 502 from api.github.com'];
    final h = harness(tester);
    await h.mount();
    expect(
      find.descendant(
        of: find.byKey(const Key('repository notice')),
        matching: find.byWidgetPredicate(
          (widget) =>
              widget is SelectableText &&
              widget.data == 'HTTP 502 from api.github.com',
        ),
      ),
      findsOneWidget,
    );
    expect(find.text('Retry'), findsOneWidget);
    await h.unmount();
  });

  testWidgets('a host without a checkout of the repository reads nothing', (
    tester,
  ) async {
    reads.hasCheckout = false;
    final h = harness(tester);
    await h.mount();
    expect(find.textContaining('No checkout here'), findsOneWidget);
    expect(find.text('Fix login timeout'), findsNothing);
    await h.unmount();
  });

  testWidgets('the list re-reads every five minutes only while on screen', (
    tester,
  ) async {
    final h = harness(tester);
    await h.mount();
    final opened = h.reads_;
    await tester.pump(const Duration(minutes: 5));
    await tester.pump();
    expect(h.reads_, opened + 1);
    await h.unmount();
    await tester.pump(const Duration(minutes: 5));
    await tester.pump();
    expect(h.reads_, opened + 1);
  });

  testWidgets(
    'a hidden Liquid stops re-reading the list and catches up once it '
    'shows again',
    (tester) async {
      void enter(List<AppLifecycleState> states) =>
          states.forEach(tester.binding.handleAppLifecycleStateChanged);
      addTearDown(
        () => enter([AppLifecycleState.inactive, AppLifecycleState.resumed]),
      );
      final h = harness(tester);
      await h.mount();
      final opened = h.reads_;
      enter([AppLifecycleState.inactive, AppLifecycleState.hidden]);
      await tester.pump(const Duration(minutes: 20));
      expect(h.reads_, opened);

      enter([AppLifecycleState.inactive, AppLifecycleState.resumed]);
      await tester.pumpAndSettle();
      expect(h.reads_, opened);
      await tester.pump(const Duration(minutes: 5));
      await tester.pump();
      expect(h.reads_, opened + 1);

      enter([AppLifecycleState.inactive, AppLifecycleState.hidden]);
      h.workspace.repositoryLists
          .of('$repositorySource/pullRequests/${_pullTabs().first.id}')
          .refreshedAt = DateTime.now().subtract(
        const Duration(minutes: 6),
      );
      enter([AppLifecycleState.inactive, AppLifecycleState.resumed]);
      await tester.pumpAndSettle();
      expect(h.reads_, opened + 2);
      await h.unmount();
    },
  );

  testWidgets('the read-only grid ignores typing', (tester) async {
    final h = harness(tester);
    await h.mount();
    await tester.tap(find.text('Fix login timeout'));
    await tester.pumpAndSettle();
    final fields = find.byType(EditableText).evaluate().length;
    await tester.sendKeyEvent(LogicalKeyboardKey.keyX);
    await tester.pumpAndSettle();
    expect(find.text('Fix login timeout'), findsOneWidget);
    expect(find.byType(EditableText), findsNWidgets(fields));
    expect(find.text('x'), findsNothing);
    await h.unmount();
  });

  testWidgets('the sort menu says it sorts the rows read so far', (
    tester,
  ) async {
    final h = harness(tester);
    await h.mount();
    await tester.tap(find.byKey(const Key('sort')));
    await tester.pumpAndSettle();
    expect(find.text('Sorts the loaded rows'), findsOneWidget);
    await h.unmount();
  });

  testWidgets('Load more appends the next page without repeating a row', (
    tester,
  ) async {
    git.listNext = [const BridgeListCursor(key: 'page', cursor: 'next')];
    git.listedNext = [prOf(190, 'Older work'), prOf(212, 'Fix login timeout')];
    final h = harness(tester);
    await h.mount();
    await tester.tap(find.text('Load more pull requests'));
    await tester.pumpAndSettle();
    expect(find.text('Older work'), findsOneWidget);
    expect(find.byKey(const Key('row 212')), findsOneWidget);
    await h.unmount();
  });

  testWidgets('a refresh after Load more keeps the loaded rows and their '
      'place, and puts new rows in front', (tester) async {
    git.listNext = [const BridgeListCursor(key: 'page', cursor: 'next')];
    git.listedNext = [prOf(190, 'Older work')];
    final h = harness(tester);
    await h.mount();
    await tester.tap(find.text('Load more pull requests'));
    await tester.pumpAndSettle();
    await h.refresh();
    expect(find.text('Older work'), findsOneWidget);
    expect(find.text('Load more pull requests'), findsNothing);
    git.listed = [prOf(215, 'Add CSV export'), ...git.listed];
    await h.refresh();
    await tester.tap(find.text('1 new pull request'));
    await tester.pumpAndSettle();
    expect(find.text('Add CSV export'), findsOneWidget);
    expect(find.text('Older work'), findsOneWidget);
    await h.unmount();
  });

  testWidgets(
    'a page that Load more reads after a refresh started is dropped',
    (tester) async {
      git.listNext = [const BridgeListCursor(key: 'page', cursor: 'next')];
      git.listedNext = [prOf(190, 'Older work')];
      final h = harness(tester);
      await h.mount();
      final more = git.gates['listMore'] = Completer<void>();
      await tester.tap(find.text('Load more pull requests'));
      await tester.pump();
      await h.refresh();
      more.complete();
      await tester.pumpAndSettle();
      expect(find.text('Older work'), findsNothing);
      await h.unmount();
    },
  );

  RepositoryList boundList() {
    final list = RepositoryList();
    addTearDown(list.dispose);
    return list..bind(
      reads: reads,
      repository: watershedRepository,
      environment: 'env-mac',
      onNotFound: () {},
    );
  }

  List<String> keysOf(RepositoryList list) => [
    for (final row in list.rows) row.key,
  ];

  test('a row closed while a new one arrives leaves the list', () async {
    git.listed = [prOf(1, 'A'), prOf(2, 'B'), prOf(3, 'C')];
    final list = boundList();
    const query = RepositoryQuery(list: BridgeSourceList.pullRequests);
    await list.refresh(query);
    git.listed = [prOf(4, 'D'), prOf(1, 'A'), prOf(2, 'B')];
    await list.refresh(query);
    list.showWaiting();
    await list.refresh(query);
    expect(keysOf(list), ['4', '1', '2']);
  });

  test(
    'after Load more a refresh keeps the rows that moved to another page and '
    'drops the closed ones',
    () async {
      const query = RepositoryQuery(list: BridgeSourceList.pullRequests);
      final [a, b, c, e] = [
        prOf(1, 'A'),
        prOf(2, 'B'),
        prOf(3, 'C'),
        prOf(5, 'E'),
      ];
      final [f, g] = [prOf(6, 'F'), prOf(7, 'G')];
      for (final (reason, first, second, shown, waiting) in [
        ('2 closed', [a, c], [e], ['1', '3', '5'], 0),
        ('3 closed', [a, b], [e], ['1', '2', '5'], 0),
        ('2 moved down unseen', [a], [b, c, e], ['1', '2', '3', '5'], 0),
        (
          'the first page has no match',
          <BridgePullRequestSummary>[],
          [c, e],
          ['3', '5'],
          0,
        ),
        ('6 opened', [f, a], [b, c, e], ['1', '2', '3', '5'], 1),
        ('5 moved up, 6 opened', [f, e], [a, b, c], ['1', '2', '3', '5'], 1),
        ('6 and 7 opened', [g, f], [a, b, c, e], ['1', '2', '3', '5'], 2),
        (
          '2 read twice while moving',
          [a, b],
          [b, c, e],
          ['1', '2', '3', '5'],
          0,
        ),
      ]) {
        git
          ..listed = [a, b]
          ..listNext = [const BridgeListCursor(key: 'page', cursor: 'next')]
          ..listedNext = [c, e];
        final list = boundList();
        await list.refresh(query);
        await list.loadMore();
        git
          ..listed = first
          ..listedNext = second;
        await list.refresh(query);
        expect(keysOf(list), shown, reason: reason);
        expect(list.waitingCount, waiting, reason: reason);
        expect(list.hasMore, isFalse, reason: reason);
        await list.refresh(query);
        expect(keysOf(list), shown, reason: '$reason, read again');
        expect(list.waitingCount, waiting, reason: '$reason, read again');
      }
    },
  );

  test('an older row that fills the place of a closed one joins the end and is '
      'not new', () async {
    const query = RepositoryQuery(list: BridgeSourceList.pullRequests);
    git
      ..listed = [prOf(9, 'A'), prOf(8, 'B')]
      ..listNext = [const BridgeListCursor(key: 'page', cursor: 'next')]
      ..listedNext = [prOf(7, 'C'), prOf(6, 'D')];
    final list = boundList();
    await list.refresh(query);
    await list.loadMore();
    git.listedNext = [prOf(6, 'D'), prOf(5, 'E')];
    await list.refresh(query);
    expect(keysOf(list), ['9', '8', '6', '5']);
    expect(list.waitingCount, 0);

    git.listed = [prOf(10, 'F'), prOf(9, 'A')];
    await list.refresh(query);
    expect(list.waitingCount, 1);

    git
      ..listed = [prOf(20, 'X')]
      ..listNext = null;
    await list.refresh(query);
    expect(keysOf(list), ['20']);
    expect(list.waitingCount, 0);
  });

  test('a new search shows only its own rows when its first read failed or was '
      'overtaken', () async {
    const open = RepositoryQuery(list: BridgeSourceList.pullRequests);
    const closed = RepositoryQuery(
      list: BridgeSourceList.pullRequests,
      filters: {'state': 'closed'},
    );
    git
      ..listed = [prOf(1, 'A'), prOf(2, 'B')]
      ..listNext = [const BridgeListCursor(key: 'page', cursor: 'next')];
    final list = boundList();
    await list.refresh(open);
    expect(list.hasMore, isTrue);

    git
      ..listed = [prOf(2, 'B'), prOf(8, 'H')]
      ..listReason = BridgeReadProblem.unreachable;
    await list.refresh(closed);
    expect(list.hasMore, isFalse);

    git.listReason = null;
    await list.refresh(closed);
    expect(keysOf(list), ['2', '8']);
    expect(list.waitingCount, 0);

    git.listed = [prOf(1, 'A')];
    await (list.refresh(open), list.refresh(open)).wait;
    expect(keysOf(list), ['1']);
    expect(list.waitingCount, 0);
  });

  test(
    'a search that fails leaves the pages of the list before it loaded',
    () async {
      const all = RepositoryQuery(list: BridgeSourceList.pullRequests);
      git
        ..listed = [prOf(1, 'A')]
        ..listNext = [const BridgeListCursor(key: 'page', cursor: 'next')]
        ..listedNext = [prOf(2, 'B')];
      final list = boundList();
      await list.refresh(all);
      await list.loadMore();
      git.listReason = BridgeReadProblem.unreachable;
      await list.refresh(
        const RepositoryQuery(list: BridgeSourceList.pullRequests, search: 'x'),
      );
      git.listReason = null;
      await list.refresh(all);
      expect(keysOf(list), ['1', '2']);
      expect(list.hasMore, isFalse);
    },
  );

  test('a refresh whose later page fails keeps every row, and a new search '
      'reads one page again', () async {
    const query = RepositoryQuery(list: BridgeSourceList.pullRequests);
    git
      ..listed = [prOf(1, 'A'), prOf(2, 'B')]
      ..listNext = [const BridgeListCursor(key: 'page', cursor: 'next')]
      ..listedNext = [prOf(3, 'C')];
    final list = boundList();
    await list.refresh(query);
    await list.loadMore();
    git
      ..listed = [prOf(1, 'A')]
      ..failures['listMore'] = 'offline';
    await list.refresh(query);
    expect(keysOf(list), ['1', '2', '3']);
    expect(list.problem, isNotNull);

    await list.refresh(
      const RepositoryQuery(list: BridgeSourceList.pullRequests, search: 'a'),
    );
    expect(keysOf(list), ['1']);
    expect(list.problem, isNull);
    expect(list.hasMore, isTrue);
  });

  test('a Source pointed at another repository shows only that '
      'repository’s rows', () async {
    final list = RepositoryList();
    addTearDown(list.dispose);
    void bindTo(String name) => list.bind(
      reads: reads,
      repository: BridgeSourceRepository(owner: 'acme', name: name),
      environment: 'env-mac',
      onNotFound: () {},
    );
    const query = RepositoryQuery(list: BridgeSourceList.pullRequests);
    bindTo('api');
    await list.refresh(query);
    git.listed = [prOf(3, 'Web work')];
    bindTo('web');
    await list.refresh(query);
    expect([for (final row in list.rows) row.title], ['Web work']);
    expect(list.waitingCount, 0);
  });

  test(
    'a rate limit lifts after its wait while the list is off screen',
    () async {
      git.listReason = BridgeReadProblem.rateLimited;
      final list = RepositoryList(limitWait: const Duration(milliseconds: 1));
      addTearDown(list.dispose);
      list.bind(
        reads: reads,
        repository: watershedRepository,
        environment: 'env-mac',
        onNotFound: () {},
      );
      const query = RepositoryQuery(list: BridgeSourceList.pullRequests);
      await list.refresh(query);
      await Future<void>.delayed(const Duration(milliseconds: 5));
      await list.refresh(query);
      expect(git.calls.where((call) => call.startsWith('list')), hasLength(2));
    },
  );

  test('the Sources that cannot refresh change only when a list’s problem '
      'does', () async {
    final cache = RepositoryCache();
    addTearDown(cache.dispose);
    var changes = 0;
    cache.stuckSources.addListener(() => changes++);
    final list = cache.of('$repositorySource/pullRequests/open')
      ..bind(
        reads: reads,
        repository: watershedRepository,
        environment: 'env-mac',
        onNotFound: () {},
      );
    const query = RepositoryQuery(list: BridgeSourceList.pullRequests);
    await list.refresh(query);
    await list.refresh(query);
    expect(changes, 0);
    git.listProblems = ['GitHub is down'];
    await list.refresh(query);
    expect(cache.stuckSources.value, {repositorySource});
    expect(changes, 1);
  });

  testWidgets('a Source reads through its Read through host, never this Mac', (
    tester,
  ) async {
    final h = harness(tester);
    await h.mount(readThrough: 'env-build');
    expect(reads.checkedAt, isNotEmpty);
    expect(reads.checkedAt.toSet(), {'env-build'});
    expect(
      find.text(
        'Open-Equilibrium/watershed on GitHub · read through Build box',
      ),
      findsOneWidget,
    );
    await h.unmount();
  });

  testWidgets('a Source without a Read through host reads through the host of '
      'its threads', (tester) async {
    final h = harness(tester);
    await h.mount();
    expect(reads.checkedAt.toSet(), {'env-mac'});
    await h.unmount();
  });

  testWidgets('a Read through host that is offline says so and reads nothing', (
    tester,
  ) async {
    reads.hosts.remove('env-build');
    final h = harness(tester);
    await h.mount(readThrough: 'env-build');
    expect(reads.checkedAt, isEmpty);
    expect(find.textContaining('Can’t reach'), findsOneWidget);
    await h.unmount();
  });

  testWidgets('a repository renamed on GitHub is followed once, on open', (
    tester,
  ) async {
    reads.lookups['Open-Equilibrium/watershed'] =
        const BridgeGitHubRepositoryLookup(
          repository: BridgeGitHubRepository(
            nameWithOwner: 'Open-Equilibrium/watershed-tools',
            url: 'https://github.com/Open-Equilibrium/watershed-tools',
            sshUrl: 'git@github.com:Open-Equilibrium/watershed-tools.git',
            renamed: true,
          ),
        );
    final h = harness(tester);
    await h.mount();
    expect(h.fake.renames, hasLength(1));
    expect(h.fake.renames.single.$2.name, 'watershed-tools');
    await h.refresh();
    expect(reads.checkedNames.last, 'watershed-tools');
    await h.unmount();
  });

  testWidgets('the rows are read while GitHub is asked about a rename', (
    tester,
  ) async {
    final gate = reads.lookupGate = Completer<void>();
    final h = harness(tester);
    await h.mount();
    expect(find.text('Fix login timeout'), findsOneWidget);
    gate.complete();
    await tester.pumpAndSettle();
    await h.unmount();
  });

  testWidgets('a failed read of the host’s threads still shows the rows', (
    tester,
  ) async {
    reads.threadsError = StateError('The host closed the connection');
    final h = harness(tester);
    await h.mount();
    expect(find.text('Fix login timeout'), findsOneWidget);
    await h.unmount();
  });

  testWidgets('the rows are read while the host’s threads are still read', (
    tester,
  ) async {
    reads.threadsGate = Completer<void>();
    final h = harness(tester);
    await h.mount();
    expect(find.text('Fix login timeout'), findsOneWidget);
    reads.threadsGate!.complete();
    await h.unmount();
  });

  testWidgets('Refresh in the sidebar keeps the View tab and the open peek', (
    tester,
  ) async {
    final h = harness(tester);
    await h.mount();
    await tester.tap(find.text('Closed'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Fix login timeout'));
    await tester.pumpAndSettle();
    final calls = git.calls.length;
    h.workspace.reread(repositorySource);
    await tester.pumpAndSettle();
    expect(git.calls.skip(calls), contains('list closed all'));
    expect(git.calls.skip(calls), isNot(contains('list open all')));
    expect(find.byKey(const Key('repository peek')), findsOneWidget);
    await h.unmount();
  });

  testWidgets('another Read through host keeps the View tab and closes the '
      'peek read through the old one', (tester) async {
    final h = harness(tester);
    await h.mount();
    await tester.tap(find.text('Closed'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Fix login timeout'));
    await tester.pumpAndSettle();
    await h.workspace.setReadThrough(repositorySource, 'env-build');
    await tester.pumpAndSettle();
    expect(reads.checkedAt.last, 'env-build');
    expect(git.calls.last, 'list closed all');
    expect(find.byKey(const Key('repository peek')), findsNothing);
    await h.unmount();
  });

  testWidgets('a repository GitHub did not rename is not followed', (
    tester,
  ) async {
    reads.lookups['Open-Equilibrium/watershed'] =
        const BridgeGitHubRepositoryLookup(
          repository: BridgeGitHubRepository(
            nameWithOwner: 'Open-Equilibrium/watershed',
            url: 'https://github.com/Open-Equilibrium/watershed',
            sshUrl: 'git@github.com:Open-Equilibrium/watershed.git',
            renamed: false,
          ),
        );
    final h = harness(tester);
    await h.mount();
    expect(h.fake.renames, isEmpty);
    await h.unmount();
  });

  testWidgets('a filter chosen on a View tab is saved on that tab, once', (
    tester,
  ) async {
    final h = harness(tester);
    await h.mount();
    await tester.tap(find.text('Filter'));
    await tester.pumpAndSettle();
    await tester.tap(
      find.descendant(
        of: find.byKey(const Key('table query menu')),
        matching: find.text('Approved'),
      ),
    );
    await tester.pumpAndSettle();

    expect(h.fake.tabUpdates, hasLength(1));
    final (_, tab, setup) = h.fake.tabUpdates.single;
    expect(tab, 'open');
    expect(
      setup.filters.map((filter) => (filter.field, filter.value)),
      contains(('review', 'approved')),
    );
    expect(git.calls.last, 'list open all approved');
    await h.unmount();
  });

  testWidgets('a sort chosen on a View tab is saved on that tab', (
    tester,
  ) async {
    final h = harness(tester);
    await h.mount();
    await tester.tap(find.byKey(const Key('sort')));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Title A–Z'));
    await tester.pumpAndSettle();

    expect(h.fake.tabUpdates.single.$3.sort, 'title');
    await h.unmount();
  });

  test('issues sorted by number count up', () {
    final rows = [
      for (final number in [100, 9, 10]) IssueRow(_issue(number, 'Issue')),
    ]..sort((a, b) => compareRows('number', a, b));
    expect([for (final row in rows) row.key], ['9', '10', '100']);
  });

  testWidgets('a column hidden on a View tab is saved on that tab', (
    tester,
  ) async {
    final h = harness(tester);
    await h.mount();
    await tester.tap(find.text('Columns'));
    await tester.pumpAndSettle();
    await tester.tap(
      find.descendant(
        of: find.byKey(const Key('table query menu')),
        matching: find.text('Checks'),
      ),
    );
    await tester.pumpAndSettle();

    expect(h.fake.tabUpdates.single.$3.hidden, ['checks']);
    expect(find.text('Checks'), findsNothing);
    await h.unmount();
  });

  testWidgets('a View tab opens with the filter, sort and hidden columns it '
      'saved', (tester) async {
    final h = harness(tester);
    await h.mount(
      tabs: [
        BridgeSourceTab(
          id: 'open',
          list: BridgeSourceList.pullRequests,
          name: 'Open',
          setup: const BridgeSourceTabSetup(
            filters: [
              BridgeSourceFilter(field: 'state', value: 'open'),
              BridgeSourceFilter(field: 'review', value: 'approved'),
            ],
            sort: 'title',
            hidden: ['checks'],
            order: [],
          ),
        ),
      ],
    );
    expect(git.calls.last, 'list open all approved');
    expect(find.text('Approved'), findsWidgets);
    expect(find.text('Checks'), findsNothing);
    await h.unmount();
  });

  testWidgets('an Issues Filter menu offers the labels and assignees of the '
      'loaded issues', (tester) async {
    git.issueListing = BridgeIssueListing(
      issues: [
        _issue(
          97,
          'Export breaks on commas',
          labels: ['bug'],
          assignees: ['ana'],
        ),
      ],
      problems: const [],
      projects: const [],
      scopes: const [],
      trackers: const [],
      nextCursors: const [],
    );
    final h = harness(tester);
    await h.mount(list: BridgeSourceList.issues, tabs: _issueTabs());
    await tester.tap(find.text('Filter'));
    await tester.pumpAndSettle();

    final menu = find.byKey(const Key('table query menu'));
    expect(
      find.descendant(of: menu, matching: find.text('bug')),
      findsOneWidget,
    );
    expect(
      find.descendant(of: menu, matching: find.text('ana')),
      findsOneWidget,
    );
    expect(
      find.descendant(of: menu, matching: find.text('Mentioning me')),
      findsOneWidget,
    );
    await h.unmount();
  });

  testWidgets('a label chosen for an Issues View tab is saved on it and sent '
      'to GitHub', (tester) async {
    git.issueListing = BridgeIssueListing(
      issues: [
        _issue(97, 'Export breaks on commas', labels: ['bug']),
      ],
      problems: const [],
      projects: const [],
      scopes: const [],
      trackers: const [],
      nextCursors: const [],
    );
    final h = harness(tester);
    await h.mount(list: BridgeSourceList.issues, tabs: _issueTabs());
    await tester.tap(find.text('Filter'));
    await tester.pumpAndSettle();
    await tester.tap(
      find.descendant(of: find.byKey(const Key('table query menu')), matching: find.text('bug')),
    );
    await tester.pumpAndSettle();

    expect(h.fake.tabUpdates.single.$3.filters, [
      const BridgeSourceFilter(field: 'state', value: 'open'),
      const BridgeSourceFilter(field: 'labels', value: 'bug'),
    ]);
    expect(git.calls, contains('issues open all labels=bug'));
    await h.unmount();
  });

  testWidgets('Mentioning me is an involvement filter on the Issues list', (
    tester,
  ) async {
    final h = harness(tester);
    await h.mount(list: BridgeSourceList.issues, tabs: _issueTabs());
    await tester.tap(find.text('Filter'));
    await tester.pumpAndSettle();
    await tester.tap(
      find.descendant(
        of: find.byKey(const Key('table query menu')),
        matching: find.text('Mentioning me'),
      ),
    );
    await tester.pumpAndSettle();

    expect(git.calls.last, 'issues open mentioned');
    await h.unmount();
  });

  testWidgets('the Threads column names the threads linked to each issue', (
    tester,
  ) async {
    git.issueListing = BridgeIssueListing(
      issues: [_issue(97, 'Export breaks on commas')],
      problems: const [],
      projects: const [],
      scopes: const [],
      trackers: const [],
      nextCursors: const [],
    );
    git.issueThreadList = const [
      BridgeIssueThread(
        id: 'thread-1',
        projectId: '/work/watershed',
        title: 'Fix the CSV export',
        archived: false,
        settled: false,
      ),
    ];
    final h = harness(tester);
    await h.mount(list: BridgeSourceList.issues, tabs: _issueTabs());

    expect(git.calls, contains('issue 97 threads'));
    expect(find.text('Fix the CSV export'), findsOneWidget);
    await h.unmount();
  });

  testWidgets('an issue’s threads are read once while its rows are kept; '
      'Refresh reads them again', (tester) async {
    git.issueListing = BridgeIssueListing(
      issues: [_issue(97, 'Export breaks on commas'), _issue(98, 'Typo')],
      problems: const [],
      projects: const [],
      scopes: const [],
      trackers: const [],
      nextCursors: const [],
    );
    int threadReads() =>
        git.calls.where((call) => call.endsWith(' threads')).length;
    final h = harness(tester);
    await h.mount(list: BridgeSourceList.issues, tabs: _issueTabs());
    expect(threadReads(), 2);

    await tester.pump(const Duration(minutes: 5));
    await tester.pumpAndSettle();
    expect(threadReads(), 2);

    await h.refresh();
    expect(threadReads(), 4);
    await h.unmount();
  });

  testWidgets('issue threads are read for the rows on screen first', (
    tester,
  ) async {
    git.issueListing = BridgeIssueListing(
      issues: [for (var n = 1; n <= 50; n++) _issue(n, 'Issue $n')],
      problems: const [],
      projects: const [],
      scopes: const [],
      trackers: const [],
      nextCursors: const [],
    );
    final h = harness(tester);
    await h.mount(list: BridgeSourceList.issues, tabs: _issueTabs());

    final read = git.calls.where((call) => call.endsWith(' threads')).toList();
    expect(read, contains('issue 1 threads'));
    expect(read, isNot(contains('issue 50 threads')));
    await h.unmount();
  });

  testWidgets('the Branches list names its rows branches', (tester) async {
    git.remoteBranchList = const [];
    final h = harness(tester);
    await h.mount(
      list: BridgeSourceList.branches,
      tabs: [sourceTabOf('all', BridgeSourceList.branches, 'All')],
    );
    expect(find.text('Search branches…'), findsOneWidget);
    expect(find.text('No branches yet.'), findsOneWidget);
    await h.unmount();
  });

  testWidgets('a With pull request tab lists only the branches with one', (
    tester,
  ) async {
    git.remoteBranchList = const [
      BridgeRemoteBranch(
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
        pullRequest: BridgePullRequestSummary(
          number: 218,
          title: 'Rate limit headers',
          url: 'https://github.com/Open-Equilibrium/watershed/pull/218',
          state: 'open',
          draft: false,
          base: 'main',
          head: 'feat/rate-limit-headers',
          updated: '2026-11-16T10:00:00.000Z',
        ),
      ),
    ];
    final h = harness(tester);
    await h.mount(
      list: BridgeSourceList.branches,
      tabs: [
        sourceTabOf('with', BridgeSourceList.branches, 'With pull request', [
          ('pull_request', 'with'),
        ]),
      ],
    );
    expect(find.text('main'), findsNothing);
    expect(find.text('feat/rate-limit-headers'), findsOneWidget);
    await h.unmount();
  });

  testWidgets(
    'a row reads its summary once, then its cells read their columns',
    (tester) async {
      final h = harness(tester);
      await h.mount();
      expect(
        find.bySemanticsLabel(
          RegExp(
            r'^Pull request 212, Fix login timeout, open, approved, checks passing, by octo, updated .+ ago$',
          ),
        ),
        findsOneWidget,
      );
      expect(
        find.bySemanticsLabel(RegExp(r'^Checks\s+Passing$')),
        findsNWidgets(2),
      );
      await h.unmount();
    },
  );

  testWidgets(
    'the grid is named by its list, View tab, row count and refresh',
    (tester) async {
      final h = harness(tester);
      await h.mount();
      expect(
        find.bySemanticsLabel(
          'Pull requests, Open, 2 rows, refreshed just now',
        ),
        findsOneWidget,
      );
      await h.unmount();
    },
  );

  testWidgets('View tabs read their position and whether they are selected', (
    tester,
  ) async {
    final h = harness(tester);
    await h.mount();
    expect(
      find.bySemanticsLabel('Open, View tab 1 of 3, selected'),
      findsOneWidget,
    );
    expect(find.bySemanticsLabel('Reviewing, View tab 2 of 3'), findsOneWidget);
    await h.unmount();
  });

  testWidgets('the selected View tab opens its menu on a click or as a '
      'button, and Rename renames it in place', (tester) async {
    final handle = tester.ensureSemantics();
    final h = harness(tester);
    await h.mount();
    tester.semantics.tap(
      find.semantics.byLabel('Open, View tab 1 of 3, selected'),
    );
    await tester.pumpAndSettle();
    expect(find.text('Copy link'), findsOneWidget);
    expect(find.text('Delete tab'), findsOneWidget);
    await tester.tap(find.text('Rename'));
    await tester.pumpAndSettle();
    await tester.enterText(find.byKey(const Key('view name')), 'Mine');
    await tester.testTextInput.receiveAction(TextInputAction.done);
    await tester.pumpAndSettle();

    expect(
      [for (final tab in h.fake.sourceTabList[repositorySource]!) tab.name],
      ['Mine', 'Reviewing', 'Closed'],
    );
    expect(find.text('Mine'), findsOneWidget);
    expect(git.calls.where((call) => call.startsWith('list')), hasLength(1));
    handle.dispose();
    await h.unmount();
  });

  testWidgets('Delete tab removes a View tab and shows its neighbor', (
    tester,
  ) async {
    final h = harness(tester);
    await h.mount();
    await tester.tap(find.text('Reviewing'), buttons: kSecondaryButton);
    await tester.pumpAndSettle();
    await tester.tap(find.text('Delete tab'));
    await tester.pumpAndSettle();

    expect(
      [for (final tab in h.fake.sourceTabList[repositorySource]!) tab.id],
      ['open', 'closed'],
    );
    expect(
      find.bySemanticsLabel('Open, View tab 1 of 2, selected'),
      findsOneWidget,
    );
    await h.unmount();
  });

  testWidgets('a View tab dragged onto another takes its place', (
    tester,
  ) async {
    final h = harness(tester);
    await h.mount();
    await tester.timedDrag(
      find.text('Closed'),
      tester.getCenter(find.text('Open')) -
          tester.getCenter(find.text('Closed')),
      const Duration(milliseconds: 300),
    );
    await tester.pumpAndSettle();

    expect(
      [for (final tab in h.fake.sourceTabList[repositorySource]!) tab.id],
      ['closed', 'open', 'reviewing'],
    );
    await h.unmount();
  });

  testWidgets('a checks cell shows the rollup glyph the pull request page '
      'shows', (tester) async {
    git.listed = [prOf(230, 'Slow tests', checksState: 'pending')];
    final h = harness(tester);
    await h.mount();
    final (icon, _) = rollupIcon('pending', WsPalette.light);
    expect(
      find.descendant(
        of: find.byKey(const Key('row 230')),
        matching: find.byIcon(icon),
      ),
      findsOneWidget,
    );
    await h.unmount();
  });

  testWidgets('the list title is the page heading', (tester) async {
    final h = harness(tester);
    await h.mount();
    expect(
      tester
          .getSemantics(find.bySemanticsLabel('Pull requests'))
          .flagsCollection
          .isHeader,
      isTrue,
    );
    await h.unmount();
  });

  testWidgets('a wait for new rows is a live region', (tester) async {
    final h = harness(tester);
    await h.mount();
    git.listed = [
      prOf(215, 'Add CSV export'),
      prOf(212, 'Fix login timeout'),
      prOf(218, 'Rate limit headers'),
    ];
    await h.refresh();
    final chip = tester.getSemantics(
      find.bySemanticsLabel('1 new pull request'),
    );
    expect(chip.flagsCollection.isLiveRegion, isTrue);
    await h.unmount();
  });

  testWidgets('a problem notice is a live region', (tester) async {
    final h = harness(tester);
    await h.mount();
    git.listed = [];
    git.listReason = BridgeReadProblem.notFound;
    await h.refresh();
    final notice = tester.getSemantics(
      find.byKey(const Key('repository notice')),
    );
    expect(notice.flagsCollection.isLiveRegion, isTrue);
    await h.unmount();
  });

  testWidgets('a refresh the person asks for announces what it read', (
    tester,
  ) async {
    final announced = <String>[];
    final messenger =
        TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
    messenger.setMockMessageHandler('flutter/accessibility', (message) async {
      final event =
          const StandardMessageCodec().decodeMessage(message)!
              as Map<Object?, Object?>;
      if (event['type'] == 'announce') {
        announced.add(
          (event['data']! as Map<Object?, Object?>)['message']! as String,
        );
      }
      return null;
    });
    addTearDown(
      () => messenger.setMockMessageHandler('flutter/accessibility', null),
    );
    final h = harness(tester);
    await h.mount();
    expect(announced, isEmpty);
    await h.refresh();
    expect(announced, ['Read 2 pull requests']);
    await h.unmount();
  });

  testWidgets('Tab reaches the new rows chip before the rows', (tester) async {
    final h = harness(tester);
    await h.mount();
    git.listed = [
      prOf(215, 'Add CSV export'),
      prOf(212, 'Fix login timeout'),
      prOf(218, 'Rate limit headers'),
    ];
    await h.refresh();
    await tester.tap(find.byKey(const Key('repository search')));
    await tester.pumpAndSettle();
    final reached = <Key?>[];
    for (var step = 0; step < 60 && reached.isEmpty; step++) {
      await tester.sendKeyEvent(LogicalKeyboardKey.tab);
      await tester.pump();
      final focus = FocusManager.instance.primaryFocus?.context;
      final stop = focus?.findAncestorWidgetOfExactType<InkWell>()?.key;
      if (stop == const Key('new rows') || stop == const Key('row 212')) {
        reached.add(stop);
      }
    }
    expect(reached.first, const Key('new rows'));
    await h.unmount();
  });

  testWidgets('+ on Issues offers the issue views saved on this device, each '
      'becoming a View tab once', (tester) async {
    issueViews.value = [
      (
        name: 'Mine',
        filters: const IssueFilters(
          state: 'all',
          involvement: 'assigned',
          assignee: 'akim',
        ),
      ),
    ];
    addTearDown(() => issueViews.value = const []);
    final h = harness(tester);
    await h.mount(
      list: BridgeSourceList.issues,
      tabs: [
        sourceTabOf('open', BridgeSourceList.issues, 'Open', [
          ('state', 'open'),
        ]),
      ],
    );
    await tester.tap(find.byKey(const Key('view add')));
    await tester.pumpAndSettle();
    expect(find.text('Saved on this device'), findsOneWidget);
    await tester.tap(find.text('Mine'));
    await tester.pumpAndSettle();

    final added = h.fake.sourceTabList[repositorySource]!.last;
    expect(added.name, 'Mine');
    expect(added.list, BridgeSourceList.issues);
    expect(
      {for (final filter in added.setup.filters) filter.field: filter.value},
      {'state': 'all', 'involvement': 'assigned', 'assignee': 'akim'},
    );
    expect(find.byKey(const Key('view add')), findsNothing);
    expect(git.calls.where((call) => call.startsWith('issues')), hasLength(2));
    await h.unmount();
  });
  testWidgets('a repository that is gone or not visible offers Change '
      'repository… and Remove Source…, which the page hands to its owner', (
    tester,
  ) async {
    var changed = 0;
    var removed = 0;
    git.listReason = BridgeReadProblem.notFound;
    final workspace = WorkspaceState(repositoryWorkspace(tabs: _pullTabs()));
    addTearDown(workspace.dispose);
    final session = SessionState(FakeAgentHost());
    addTearDown(session.dispose);
    await mountRepositoryList(
      tester,
      workspace,
      session: session,
      reads: reads,
      onChangeRepository: () => changed++,
      onRemoveSource: () => removed++,
    );
    await tester.tap(find.text('Change repository…'));
    await tester.tap(find.text('Remove Source…'));
    await tester.pumpAndSettle();
    expect((changed, removed), (1, 1));
  });
}
