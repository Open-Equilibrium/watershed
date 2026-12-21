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
import 'focus_kit.dart' show tap;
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

  Future<void> refresh() => tap(tester, find.byKey(const Key('refresh')));

  int get listReads =>
      git.calls.where((call) => call.startsWith('list')).length;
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

  void listTest(
    String name,
    Future<void> Function(WidgetTester tester, _Harness h) run,
  ) => testWidgets(name, (tester) async {
    final h = _Harness(tester, git, reads);
    try {
      await run(tester, h);
    } finally {
      await h.unmount();
    }
  });

  listTest('a View tab’s filters are the query the checkout receives', (
    tester,
    h,
  ) async {
    await h.mount();
    expect(git.calls.last, 'list open all');
    await tap(tester, find.text('Reviewing'));
    expect(git.calls.last, 'list open reviewing');
    await tap(tester, find.text('Closed'));
    expect(git.calls.last, 'list closed all');
  });

  listTest('a refresh keeps the rows on screen and offers the new ones '
      'above them, without moving the focused row', (tester, h) async {
    await h.mount();
    await tap(tester, find.text('Fix login timeout'));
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
    await tap(tester, find.text('1 new pull request'));
    expect(find.text('Add CSV export'), findsOneWidget);
    expect(find.text('1 new pull request'), findsNothing);
  });

  listTest('a signed-out host shows its fix and keeps the rows read', (
    tester,
    h,
  ) async {
    git.listReason = BridgeReadProblem.signedOut;
    await h.mount();
    expect(
      find.textContaining('GitHub is not signed in on This Mac'),
      findsOneWidget,
    );
    expect(find.text('gh auth login'), findsOneWidget);
    expect(find.text('Check again'), findsOneWidget);
  });

  listTest('a missing GitHub CLI says how to install it on that host', (
    tester,
    h,
  ) async {
    git.listReason = BridgeReadProblem.cliMissing;
    reads.status = const BridgeGitHubStatus(
      state: BridgeGitHubState.cliMissing,
    );
    await h.mount();
    expect(
      find.text('Install the GitHub CLI (gh) on This Mac'),
      findsOneWidget,
    );
    expect(find.text('Check again'), findsOneWidget);
  });

  listTest('an undetermined GitHub state is never reported as signed out', (
    tester,
    h,
  ) async {
    git.listReason = BridgeReadProblem.other;
    git.listProblems = ['GitHub answered in a form Meta-Harness does not know'];
    reads.status = const BridgeGitHubStatus(state: BridgeGitHubState.unknown);
    await h.mount();
    expect(
      find.text('Can’t tell if GitHub is signed in on This Mac.'),
      findsOneWidget,
    );
    expect(find.textContaining('not signed in'), findsNothing);
  });

  listTest('a rate limit dims Refresh and names no reset time', (
    tester,
    h,
  ) async {
    git.listReason = BridgeReadProblem.rateLimited;
    await h.mount();
    expect(find.textContaining('rate limit'), findsOneWidget);
    expect(find.textContaining('UTC'), findsNothing);
    final before = h.listReads;
    await h.refresh();
    expect(h.listReads, before);
  });

  listTest('a repository that is gone or not visible clears its rows', (
    tester,
    h,
  ) async {
    await h.mount();
    expect(find.text('Fix login timeout'), findsOneWidget);
    git.listed = [];
    git.listReason = BridgeReadProblem.notFound;
    await h.refresh();
    expect(find.text('Fix login timeout'), findsNothing);
    expect(find.text('Not found or no access'), findsOneWidget);
    expect(find.text('Change repository…'), findsOneWidget);
    expect(find.text('Remove Source…'), findsOneWidget);
  });

  listTest('an Issues list that is gone or not visible says so too', (
    tester,
    h,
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
    await h.mount(list: BridgeSourceList.issues, tabs: _issueTabs());
    expect(find.text('Not found or no access'), findsOneWidget);
  });

  listTest('a repository that is gone drops the rows of every View tab of '
      'its Source', (tester, h) async {
    await h.mount();
    await tap(tester, find.text('Reviewing'));
    git.listed = [];
    git.listReason = BridgeReadProblem.notFound;
    await h.refresh();
    expect(find.text('Not found or no access'), findsOneWidget);
    expect(
      h.workspace.repositoryLists.of('source-1/pullRequests/open').rows,
      isEmpty,
    );
  });

  listTest('an unreachable host keeps what it read and offers a retry', (
    tester,
    h,
  ) async {
    await h.mount();
    git.listReason = BridgeReadProblem.unreachable;
    await h.refresh();
    expect(find.text('Fix login timeout'), findsOneWidget);
    expect(find.textContaining('Can’t reach This Mac'), findsOneWidget);
    expect(find.text('Retry'), findsOneWidget);
  });

  listTest('GitHub’s own message in a notice can be selected to copy it', (
    tester,
    h,
  ) async {
    git.listReason = BridgeReadProblem.other;
    git.listProblems = ['HTTP 502 from api.github.com'];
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
  });

  listTest('a host without a checkout of the repository reads nothing', (
    tester,
    h,
  ) async {
    reads.hasCheckout = false;
    await h.mount();
    expect(find.textContaining('No checkout here'), findsOneWidget);
    expect(find.text('Fix login timeout'), findsNothing);
  });

  listTest('the list re-reads every five minutes only while on screen', (
    tester,
    h,
  ) async {
    await h.mount();
    final opened = h.listReads;
    await tester.pump(const Duration(minutes: 5));
    await tester.pump();
    expect(h.listReads, opened + 1);
    await h.unmount();
    await tester.pump(const Duration(minutes: 5));
    await tester.pump();
    expect(h.listReads, opened + 1);
  });

  listTest('a hidden Liquid stops re-reading the list and catches up once it '
      'shows again', (tester, h) async {
    void enter(List<AppLifecycleState> states) =>
        states.forEach(tester.binding.handleAppLifecycleStateChanged);
    addTearDown(
      () => enter([AppLifecycleState.inactive, AppLifecycleState.resumed]),
    );
    await h.mount();
    final opened = h.listReads;
    enter([AppLifecycleState.inactive, AppLifecycleState.hidden]);
    await tester.pump(const Duration(minutes: 20));
    expect(h.listReads, opened);

    enter([AppLifecycleState.inactive, AppLifecycleState.resumed]);
    await tester.pumpAndSettle();
    expect(h.listReads, opened);
    await tester.pump(const Duration(minutes: 5));
    await tester.pump();
    expect(h.listReads, opened + 1);

    enter([AppLifecycleState.inactive, AppLifecycleState.hidden]);
    h.workspace.repositoryLists
        .of('$repositorySource/pullRequests/${_pullTabs().first.id}')
        .refreshedAt = DateTime.now().subtract(
      const Duration(minutes: 6),
    );
    enter([AppLifecycleState.inactive, AppLifecycleState.resumed]);
    await tester.pumpAndSettle();
    expect(h.listReads, opened + 2);
  });

  listTest('the read-only grid ignores typing', (tester, h) async {
    await h.mount();
    await tap(tester, find.text('Fix login timeout'));
    final fields = find.byType(EditableText).evaluate().length;
    await tester.sendKeyEvent(LogicalKeyboardKey.keyX);
    await tester.pumpAndSettle();
    expect(find.text('Fix login timeout'), findsOneWidget);
    expect(find.byType(EditableText), findsNWidgets(fields));
    expect(find.text('x'), findsNothing);
  });

  listTest('the sort menu says it sorts the rows read so far', (
    tester,
    h,
  ) async {
    await h.mount();
    await tap(tester, find.byKey(const Key('sort')));
    expect(find.text('Sorts the loaded rows'), findsOneWidget);
  });

  listTest('Load more appends the next page without repeating a row', (
    tester,
    h,
  ) async {
    git.listNext = [const BridgeListCursor(key: 'page', cursor: 'next')];
    git.listedNext = [prOf(190, 'Older work'), prOf(212, 'Fix login timeout')];
    await h.mount();
    await tap(tester, find.text('Load more pull requests'));
    expect(find.text('Older work'), findsOneWidget);
    expect(find.byKey(const Key('row 212')), findsOneWidget);
  });

  listTest('a refresh after Load more keeps the loaded rows and their '
      'place, and puts new rows in front', (tester, h) async {
    git.listNext = [const BridgeListCursor(key: 'page', cursor: 'next')];
    git.listedNext = [prOf(190, 'Older work')];
    await h.mount();
    await tap(tester, find.text('Load more pull requests'));
    await h.refresh();
    expect(find.text('Older work'), findsOneWidget);
    expect(find.text('Load more pull requests'), findsNothing);
    git.listed = [prOf(215, 'Add CSV export'), ...git.listed];
    await h.refresh();
    await tap(tester, find.text('1 new pull request'));
    expect(find.text('Add CSV export'), findsOneWidget);
    expect(find.text('Older work'), findsOneWidget);
  });

  listTest('a page that Load more reads after a refresh started is dropped', (
    tester,
    h,
  ) async {
    git.listNext = [const BridgeListCursor(key: 'page', cursor: 'next')];
    git.listedNext = [prOf(190, 'Older work')];
    await h.mount();
    final more = git.gates['listMore'] = Completer<void>();
    await tester.tap(find.text('Load more pull requests'));
    await tester.pump();
    await h.refresh();
    more.complete();
    await tester.pumpAndSettle();
    expect(find.text('Older work'), findsNothing);
  });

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

  listTest('a Source reads through its Read through host, never this Mac', (
    tester,
    h,
  ) async {
    await h.mount(readThrough: 'env-build');
    expect(reads.checkedAt, isNotEmpty);
    expect(reads.checkedAt.toSet(), {'env-build'});
    expect(
      find.text(
        'Open-Equilibrium/watershed on GitHub · read through Build box',
      ),
      findsOneWidget,
    );
  });

  listTest('a Source without a Read through host reads through the host of '
      'its threads', (tester, h) async {
    await h.mount();
    expect(reads.checkedAt.toSet(), {'env-mac'});
  });

  listTest('a Read through host that is offline says so and reads nothing', (
    tester,
    h,
  ) async {
    reads.hosts.remove('env-build');
    await h.mount(readThrough: 'env-build');
    expect(reads.checkedAt, isEmpty);
    expect(find.textContaining('Can’t reach'), findsOneWidget);
  });

  listTest('a repository renamed on GitHub is followed once, on open', (
    tester,
    h,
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
    await h.mount();
    expect(h.fake.renames, hasLength(1));
    expect(h.fake.renames.single.$2.name, 'watershed-tools');
    await h.refresh();
    expect(reads.checkedNames.last, 'watershed-tools');
  });

  listTest('the rows are read while GitHub is asked about a rename', (
    tester,
    h,
  ) async {
    final gate = reads.lookupGate = Completer<void>();
    await h.mount();
    expect(find.text('Fix login timeout'), findsOneWidget);
    gate.complete();
    await tester.pumpAndSettle();
  });

  listTest('a failed read of the host’s threads still shows the rows', (
    tester,
    h,
  ) async {
    reads.threadsError = StateError('The host closed the connection');
    await h.mount();
    expect(find.text('Fix login timeout'), findsOneWidget);
  });

  listTest('the rows are read while the host’s threads are still read', (
    tester,
    h,
  ) async {
    reads.threadsGate = Completer<void>();
    await h.mount();
    expect(find.text('Fix login timeout'), findsOneWidget);
    reads.threadsGate!.complete();
  });

  listTest('Refresh in the sidebar keeps the View tab and the open peek', (
    tester,
    h,
  ) async {
    await h.mount();
    await tap(tester, find.text('Closed'));
    await tap(tester, find.text('Fix login timeout'));
    final calls = git.calls.length;
    h.workspace.reread(repositorySource);
    await tester.pumpAndSettle();
    expect(git.calls.skip(calls), contains('list closed all'));
    expect(git.calls.skip(calls), isNot(contains('list open all')));
    expect(find.byKey(const Key('repository peek')), findsOneWidget);
  });

  listTest('another Read through host keeps the View tab and closes the '
      'peek read through the old one', (tester, h) async {
    await h.mount();
    await tap(tester, find.text('Closed'));
    await tap(tester, find.text('Fix login timeout'));
    await h.workspace.setReadThrough(repositorySource, 'env-build');
    await tester.pumpAndSettle();
    expect(reads.checkedAt.last, 'env-build');
    expect(git.calls.last, 'list closed all');
    expect(find.byKey(const Key('repository peek')), findsNothing);
  });

  listTest('a repository GitHub did not rename is not followed', (
    tester,
    h,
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
    await h.mount();
    expect(h.fake.renames, isEmpty);
  });

  listTest('a filter chosen on a View tab is saved on that tab, once', (
    tester,
    h,
  ) async {
    await h.mount();
    await tap(tester, find.text('Filter'));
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
  });

  listTest('a sort chosen on a View tab is saved on that tab', (
    tester,
    h,
  ) async {
    await h.mount();
    await tap(tester, find.byKey(const Key('sort')));
    await tap(tester, find.text('Title A–Z'));

    expect(h.fake.tabUpdates.single.$3.sort, 'title');
  });

  test('issues sorted by number count up', () {
    final rows = [
      for (final number in [100, 9, 10]) IssueRow(_issue(number, 'Issue')),
    ]..sort((a, b) => compareRows('number', a, b));
    expect([for (final row in rows) row.key], ['9', '10', '100']);
  });

  listTest('a column hidden on a View tab is saved on that tab', (
    tester,
    h,
  ) async {
    await h.mount();
    await tap(tester, find.text('Columns'));
    await tester.tap(
      find.descendant(
        of: find.byKey(const Key('table query menu')),
        matching: find.text('Checks'),
      ),
    );
    await tester.pumpAndSettle();

    expect(h.fake.tabUpdates.single.$3.hidden, ['checks']);
    expect(find.text('Checks'), findsNothing);
  });

  listTest('a View tab opens with the filter, sort and hidden columns it '
      'saved', (tester, h) async {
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
  });

  listTest('an Issues Filter menu offers the labels and assignees of the '
      'loaded issues', (tester, h) async {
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
    await h.mount(list: BridgeSourceList.issues, tabs: _issueTabs());
    await tap(tester, find.text('Filter'));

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
  });

  listTest('a label chosen for an Issues View tab is saved on it and sent '
      'to GitHub', (tester, h) async {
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
    await h.mount(list: BridgeSourceList.issues, tabs: _issueTabs());
    await tap(tester, find.text('Filter'));
    await tester.tap(
      find.descendant(
        of: find.byKey(const Key('table query menu')),
        matching: find.text('bug'),
      ),
    );
    await tester.pumpAndSettle();

    expect(h.fake.tabUpdates.single.$3.filters, [
      const BridgeSourceFilter(field: 'state', value: 'open'),
      const BridgeSourceFilter(field: 'labels', value: 'bug'),
    ]);
    expect(git.calls, contains('issues open all labels=bug'));
  });

  listTest('Mentioning me is an involvement filter on the Issues list', (
    tester,
    h,
  ) async {
    await h.mount(list: BridgeSourceList.issues, tabs: _issueTabs());
    await tap(tester, find.text('Filter'));
    await tester.tap(
      find.descendant(
        of: find.byKey(const Key('table query menu')),
        matching: find.text('Mentioning me'),
      ),
    );
    await tester.pumpAndSettle();

    expect(git.calls.last, 'issues open mentioned');
  });

  listTest('the Threads column names the threads linked to each issue', (
    tester,
    h,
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
    await h.mount(list: BridgeSourceList.issues, tabs: _issueTabs());

    expect(git.calls, contains('issue 97 threads'));
    expect(find.text('Fix the CSV export'), findsOneWidget);
  });

  listTest('an issue’s threads are read once while its rows are kept; '
      'Refresh reads them again', (tester, h) async {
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
    await h.mount(list: BridgeSourceList.issues, tabs: _issueTabs());
    expect(threadReads(), 2);

    await tester.pump(const Duration(minutes: 5));
    await tester.pumpAndSettle();
    expect(threadReads(), 2);

    await h.refresh();
    expect(threadReads(), 4);
  });

  listTest('issue threads are read for the rows on screen first', (
    tester,
    h,
  ) async {
    git.issueListing = BridgeIssueListing(
      issues: [for (var n = 1; n <= 50; n++) _issue(n, 'Issue $n')],
      problems: const [],
      projects: const [],
      scopes: const [],
      trackers: const [],
      nextCursors: const [],
    );
    await h.mount(list: BridgeSourceList.issues, tabs: _issueTabs());

    final read = git.calls.where((call) => call.endsWith(' threads')).toList();
    expect(read, contains('issue 1 threads'));
    expect(read, isNot(contains('issue 50 threads')));
  });

  listTest('the Branches list names its rows branches', (tester, h) async {
    git.remoteBranchList = const [];
    await h.mount(
      list: BridgeSourceList.branches,
      tabs: [sourceTabOf('all', BridgeSourceList.branches, 'All')],
    );
    expect(find.text('Search branches…'), findsOneWidget);
    expect(find.text('No branches yet.'), findsOneWidget);
  });

  listTest('a With pull request tab lists only the branches with one', (
    tester,
    h,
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
  });

  listTest('a row reads its summary once, then its cells read their columns', (
    tester,
    h,
  ) async {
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
  });

  listTest('the grid is named by its list, View tab, row count and refresh', (
    tester,
    h,
  ) async {
    await h.mount();
    expect(
      find.bySemanticsLabel('Pull requests, Open, 2 rows, refreshed just now'),
      findsOneWidget,
    );
  });

  listTest('View tabs read their position and whether they are selected', (
    tester,
    h,
  ) async {
    await h.mount();
    expect(
      find.bySemanticsLabel('Open, View tab 1 of 3, selected'),
      findsOneWidget,
    );
    expect(find.bySemanticsLabel('Reviewing, View tab 2 of 3'), findsOneWidget);
  });

  listTest('the selected View tab opens its menu on a click or as a '
      'button, and Rename renames it in place', (tester, h) async {
    final handle = tester.ensureSemantics();
    await h.mount();
    tester.semantics.tap(
      find.semantics.byLabel('Open, View tab 1 of 3, selected'),
    );
    await tester.pumpAndSettle();
    expect(find.text('Copy link'), findsOneWidget);
    expect(find.text('Delete tab'), findsOneWidget);
    await tap(tester, find.text('Rename'));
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
  });

  listTest('Delete tab removes a View tab and shows its neighbor', (
    tester,
    h,
  ) async {
    await h.mount();
    await tester.tap(find.text('Reviewing'), buttons: kSecondaryButton);
    await tester.pumpAndSettle();
    await tap(tester, find.text('Delete tab'));

    expect(
      [for (final tab in h.fake.sourceTabList[repositorySource]!) tab.id],
      ['open', 'closed'],
    );
    expect(
      find.bySemanticsLabel('Open, View tab 1 of 2, selected'),
      findsOneWidget,
    );
  });

  listTest('a View tab dragged onto another takes its place', (
    tester,
    h,
  ) async {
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
  });

  listTest('a checks cell shows the rollup glyph the pull request page '
      'shows', (tester, h) async {
    git.listed = [prOf(230, 'Slow tests', checksState: 'pending')];
    await h.mount();
    final (icon, _) = rollupIcon('pending', WsPalette.light);
    expect(
      find.descendant(
        of: find.byKey(const Key('row 230')),
        matching: find.byIcon(icon),
      ),
      findsOneWidget,
    );
  });

  listTest('the list title is the page heading', (tester, h) async {
    await h.mount();
    expect(
      tester
          .getSemantics(find.bySemanticsLabel('Pull requests'))
          .flagsCollection
          .isHeader,
      isTrue,
    );
  });

  listTest('a wait for new rows is a live region', (tester, h) async {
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
  });

  listTest('a problem notice is a live region', (tester, h) async {
    await h.mount();
    git.listed = [];
    git.listReason = BridgeReadProblem.notFound;
    await h.refresh();
    final notice = tester.getSemantics(
      find.byKey(const Key('repository notice')),
    );
    expect(notice.flagsCollection.isLiveRegion, isTrue);
  });

  listTest('a refresh the person asks for announces what it read', (
    tester,
    h,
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
    await h.mount();
    expect(announced, isEmpty);
    await h.refresh();
    expect(announced, ['Read 2 pull requests']);
  });

  listTest('Tab reaches the new rows chip before the rows', (tester, h) async {
    await h.mount();
    git.listed = [
      prOf(215, 'Add CSV export'),
      prOf(212, 'Fix login timeout'),
      prOf(218, 'Rate limit headers'),
    ];
    await h.refresh();
    await tap(tester, find.byKey(const Key('repository search')));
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
  });

  listTest('+ on Issues offers the issue views saved on this device, each '
      'becoming a View tab once', (tester, h) async {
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
    await h.mount(
      list: BridgeSourceList.issues,
      tabs: [
        sourceTabOf('open', BridgeSourceList.issues, 'Open', [
          ('state', 'open'),
        ]),
      ],
    );
    await tap(tester, find.byKey(const Key('view add')));
    expect(find.text('Saved on this device'), findsOneWidget);
    await tap(tester, find.text('Mine'));

    final added = h.fake.sourceTabList[repositorySource]!.last;
    expect(added.name, 'Mine');
    expect(added.list, BridgeSourceList.issues);
    expect(
      {for (final filter in added.setup.filters) filter.field: filter.value},
      {'state': 'all', 'involvement': 'assigned', 'assignee': 'akim'},
    );
    expect(find.byKey(const Key('view add')), findsNothing);
    expect(git.calls.where((call) => call.startsWith('issues')), hasLength(2));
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
    await tap(tester, find.text('Remove Source…'));
    expect((changed, removed), (1, 1));
  });
}
