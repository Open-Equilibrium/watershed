import 'dart:async';

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/pull_request_checks.dart';
import 'package:liquid/src/rust/api/git.dart';
import 'package:liquid/src/rust/api/github.dart';
import 'package:liquid/src/rust/api/source.dart';
import 'package:liquid/src/rust/third_party/meta_harness_core.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/workspace/device_views.dart';
import 'package:liquid/src/workspace/list_place.dart';
import 'package:liquid/src/workspace/repository_columns.dart';
import 'package:liquid/src/workspace/repository_rows.dart';
import 'package:liquid/src/workspace/repository_sections.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'fake_backend.dart';
import 'focus_kit.dart';
import 'messages_kit.dart' show closeMenu, pickIn;
import 'messages_pull_requests_test.dart' show summaryOf;
import 'repository_kit.dart';

List<BridgeSourceTab> _pullTabs() => [
  sourceTabOf(.pullRequests, 'Open', [('state', 'open')]),
  sourceTabOf(.pullRequests, 'Reviewing', [('involvement', 'reviewing')]),
  sourceTabOf(.pullRequests, 'Closed', [('state', 'closed')]),
];

IssueSummary _issue(
  int number,
  String title, {
  List<String> labels = const [],
  List<String> assignees = const [],
}) => IssueSummary(
  created: '',
  reference: IssueRef(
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
  sourceTabOf(.issues, 'Open', [('state', 'open')]),
  sourceTabOf(.issues, 'Assigned to me', [('involvement', 'assigned')]),
];

const query = RepositoryQuery(list: .pullRequests);

class _Harness(
  final WidgetTester tester,
  final FakeGit git,
  final FakeReads reads,
) {
  late final CoreRepository core;
  late final WorkspaceState workspace;

  Future<void> mount({
    BridgeSourceList list = .pullRequests,
    List<BridgeSourceTab>? tabs,
    String? readThrough,
  }) async {
    core = CoreRepository(tabs: tabs ?? _pullTabs(), readThrough: readThrough);
    workspace = WorkspaceState(core.bridge);
    addTearDown(workspace.dispose);
    final session = SessionState(FakeAgentHost());
    addTearDown(session.dispose);
    await mountRepositoryList(
      tester,
      workspace,
      core.page(list: list),
      session: session,
      reads: reads,
    );
  }

  Future<void> unmount() async {
    await tester.pumpWidget(const SizedBox());
    await tester.pump();
  }

  Future<void> tap(Finder finder) async {
    await tester.tap(finder);
    await tester.pumpAndSettle();
  }

  Future<void> refresh() => tap(find.byKey(const Key('refresh')));

  String get openList => '${core.source}/pullRequests/${core.tab('Open')}';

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

  void listTest(String name, Future<void> Function(_Harness h) run) =>
      testWidgets(name, (tester) async {
        final h = _Harness(tester, git, reads);
        await run(h);
        await h.unmount();
      });

  listTest('a View tab’s filters are the query the checkout receives', (
    h,
  ) async {
    await h.mount();
    expect(git.calls.last, 'list open all');
    await h.tap(find.text('Reviewing'));
    expect(git.calls.last, 'list open reviewing');
    await h.tap(find.text('Closed'));
    expect(git.calls.last, 'list closed all');
  });

  listTest('a refresh keeps the rows on screen and offers the new ones '
      'above them, without moving the focused row', (h) async {
    await h.mount();
    await h.tap(find.text('Fix login timeout'));
    final before = h.tester.getTopLeft(rowOf(212));
    git.listed = [
      prOf(215, 'Add CSV export'),
      prOf(212, 'Fix login timeout'),
      prOf(218, 'Rate limit headers'),
    ];
    await h.refresh();
    expectNone(find.text('Add CSV export'));
    expectOne(find.text('1 new pull request'));
    expect(h.tester.getTopLeft(rowOf(212)), before);
    await h.tap(find.text('1 new pull request'));
    expectOne(find.text('Add CSV export'));
    expectNone(find.text('1 new pull request'));
  });

  for (final (reason, state, problem, notice, actions, keepsRows) in const [
    (
      ReadProblem.signedOut,
      null,
      null,
      'GitHub is not signed in on This Mac. Sign in from a terminal there:',
      ['gh auth login', 'Check again'],
      true,
    ),
    (
      ReadProblem.cliMissing,
      BridgeGitHubState.cliMissing,
      null,
      'Install the GitHub CLI (gh) on This Mac',
      ['Check again'],
      true,
    ),
    (
      ReadProblem.other,
      BridgeGitHubState.unknown,
      'GitHub answered in a form Meta-Harness does not know',
      'Can’t tell if GitHub is signed in on This Mac.',
      ['Check again'],
      true,
    ),
    (
      ReadProblem.notFound,
      null,
      null,
      'Not found or no access',
      ['Change repository…', 'Remove Source…'],
      false,
    ),
    (
      ReadProblem.unreachable,
      null,
      null,
      'Can’t reach This Mac. Showing the last pull requests loaded.',
      ['Retry'],
      true,
    ),
    (
      ReadProblem.other,
      null,
      'HTTP 502 from api.github.com',
      'HTTP 502 from api.github.com',
      ['Retry'],
      true,
    ),
  ]) {
    listTest('the notice “$notice” is spoken, can be copied and names the way '
        'out', (h) async {
      await h.mount();
      git.listed = [];
      git.listReason = reason;
      git.listProblems = [?problem];
      if (state != null) reads.status = BridgeGitHubStatus(state: state);
      await h.refresh();
      final shown = find.byKey(const Key('repository notice'));
      Finder inNotice(Finder part) => inside(shown, part);
      expectOne(
        inNotice(
          find.byWidgetPredicate(
            (part) => part is SelectableText && part.data == notice,
          ),
        ),
      );
      for (final action in actions) {
        expectOne(inNotice(find.text(action)));
      }
      expect(h.tester.getSemantics(shown).flagsCollection.isLiveRegion, isTrue);
      expect(
        find.text('Fix login timeout'),
        keepsRows ? findsOneWidget : findsNothing,
      );
    });
  }

  listTest('a rate limit dims Refresh and names no reset time', (h) async {
    git.listReason = .rateLimited;
    await h.mount();
    expectOne(find.textContaining('rate limit'));
    expectNone(find.textContaining('UTC'));
    final before = h.listReads;
    await h.refresh();
    expect(h.listReads, before);
  });

  listTest('an Issues list that is gone or not visible says so too', (h) async {
    git.issueListing = issuesOf(const [], reason: .notFound);
    await h.mount(list: .issues, tabs: _issueTabs());
    expectOne(find.text('Not found or no access'));
  });

  listTest('a repository that is gone drops the rows of every View tab of '
      'its Source', (h) async {
    await h.mount();
    await h.tap(find.text('Reviewing'));
    git.listed = [];
    git.listReason = .notFound;
    await h.refresh();
    expectOne(find.text('Not found or no access'));
    expect(h.workspace.repositoryLists.of(h.openList).rows, isEmpty);
  });

  listTest('a host without a checkout of the repository reads nothing', (
    h,
  ) async {
    reads.hasCheckout = false;
    await h.mount();
    expectOne(find.textContaining('No checkout here'));
    expectNone(find.text('Fix login timeout'));
  });

  listTest('the list re-reads every five minutes only while on screen', (
    h,
  ) async {
    await h.mount();
    final opened = h.listReads;
    await h.tester.pump(const Duration(minutes: 5));
    await h.tester.pump();
    expect(h.listReads, opened + 1);
    await h.unmount();
    await h.tester.pump(const Duration(minutes: 5));
    await h.tester.pump();
    expect(h.listReads, opened + 1);
  });

  listTest('a hidden Liquid stops re-reading the list and catches up once it '
      'shows again', (h) async {
    void enter(List<AppLifecycleState> states) =>
        states.forEach(h.tester.binding.handleAppLifecycleStateChanged);
    addTearDown(() => enter([.inactive, .resumed]));
    await h.mount();
    final opened = h.listReads;
    enter([.inactive, .hidden]);
    await h.tester.pump(const Duration(minutes: 20));
    expect(h.listReads, opened);

    enter([.inactive, .resumed]);
    await h.tester.pumpAndSettle();
    expect(h.listReads, opened);
    await h.tester.pump(const Duration(minutes: 5));
    await h.tester.pump();
    expect(h.listReads, opened + 1);

    enter([.inactive, .hidden]);
    h.workspace.repositoryLists.of(h.openList).refreshedAt = .now().subtract(
      const Duration(minutes: 6),
    );
    enter([.inactive, .resumed]);
    await h.tester.pumpAndSettle();
    expect(h.listReads, opened + 2);
  });

  listTest('the read-only grid ignores typing', (h) async {
    await h.mount();
    await h.tap(find.text('Fix login timeout'));
    final fields = find.byType(EditableText).evaluate().length;
    await key(h.tester, .keyX);
    expectOne(find.text('Fix login timeout'));
    expect(find.byType(EditableText), findsNWidgets(fields));
    expectNone(find.text('x'));
  });

  listTest('the sort menu says it sorts the rows read so far', (h) async {
    await h.mount();
    await h.tap(find.byKey(const Key('sort')));
    expectOne(find.text('Sorts the loaded rows'));
  });

  listTest('Load more appends the next page without repeating a row', (
    h,
  ) async {
    git.listNext = [const BridgeListCursor(key: 'page', cursor: 'next')];
    git.listedNext = [prOf(190, 'Older work'), prOf(212, 'Fix login timeout')];
    await h.mount();
    await h.tap(find.text('Load more pull requests'));
    expectOne(find.text('Older work'));
    expectOne(rowOf(212));
  });

  listTest('a refresh after Load more keeps the loaded rows and their '
      'place, and puts new rows in front', (h) async {
    git.listNext = [const BridgeListCursor(key: 'page', cursor: 'next')];
    git.listedNext = [prOf(190, 'Older work')];
    await h.mount();
    await h.tap(find.text('Load more pull requests'));
    await h.refresh();
    expectOne(find.text('Older work'));
    expectNone(find.text('Load more pull requests'));
    git.listed = [prOf(215, 'Add CSV export'), ...git.listed];
    await h.refresh();
    await h.tap(find.text('1 new pull request'));
    expectOne(find.text('Add CSV export'));
    expectOne(find.text('Older work'));
  });

  listTest('a page that Load more reads after a refresh started is dropped', (
    h,
  ) async {
    git.listNext = [const BridgeListCursor(key: 'page', cursor: 'next')];
    git.listedNext = [prOf(190, 'Older work')];
    await h.mount();
    final more = git.gates['listMore'] = Completer<void>();
    await h.tester.tap(find.text('Load more pull requests'));
    await h.tester.pump();
    await h.refresh();
    more.complete();
    await h.tester.pumpAndSettle();
    expectNone(find.text('Older work'));
  });

  RepositoryList boundList() {
    final list = RepositoryList();
    addTearDown(list.dispose);
    return list..bind(
      RepositoryScope(reads, watershedRepository, 'env-mac'),
      onNotFound: () {},
    );
  }

  List<String> keysOf(RepositoryList list) => [
    for (final row in list.rows) row.target.item,
  ];

  test('a checkout that answers after the host changed is dropped with its '
      'rows', () async {
    final list = boundList();
    final late = reads.checkoutGate = Completer<void>();
    final old = list.refresh(query);
    reads.checkoutGate = null;
    list.bind(
      RepositoryScope(reads, watershedRepository, 'env-build'),
      onNotFound: () {},
    );
    await list.refresh(query);
    late.complete();
    await old;
    expect(list.checkout?.environment, 'env-build');
  });

  test('rows keep the checkout they were read from, and nothing opens in '
      'another one', () async {
    git
      ..listNext = [const BridgeListCursor(key: 'page', cursor: 'next')]
      ..listedNext = [prOf(190, 'Older work')];
    final list = boundList();
    await list.refresh(query);
    final read = list.checkout!.root;
    reads.root = '/work/clone';
    await list.loadMore();
    expect({for (final row in list.rows) row.target.project}, {read});
    git.listProblems = ['GitHub is down'];
    await list.refresh(query);
    expect(list.rows, hasLength(3));
    expect(list.checkout?.root, read);

    final scope = RepositoryScope(reads, watershedRepository, 'env-mac');
    final elsewhere = await scope.checkout();
    expect((await scope.opening(list.rows.first, list.checkout)())?.root, read);
    expect(await scope.opening(list.rows.first, elsewhere)(), isNull);
  });

  test('a refresh shows the rows in the order they were read', () async {
    git.listed = [prOf(1, 'A'), prOf(2, 'B')];
    final list = boundList();
    await list.refresh(query);
    git.listed = [prOf(2, 'B'), prOf(1, 'A')];
    await list.refresh(query);
    expect(keysOf(list), ['2', '1']);
  });

  test('Blocked on me sorts inside each project when projects are grouped, '
      'and dates sort by themselves', () {
    PullRequestSummary at(int number, String day, {String project = 'x'}) =>
        summaryOf(
          number: number,
          title: '$number',
          project: '/work/$project',
          updated: '2026-11-${day}T10:00:00.000Z',
        );
    final rows = [
      for (final summary in [
        at(1, '01'),
        at(2, '03', project: 'y'),
        at(3, '02'),
      ])
        PullRequestRow(summary),
    ];
    List<String> shown(String? sort, String group) => [
      for (final section in sectionsOf(
        rows,
        kind: .pullRequests,
        sort: sort,
        group: group,
        size: (_) => null,
      ))
        [?section.heading, for (final row in section.rows) row.title].join(' '),
    ];
    expect(shown('blocked', 'project'), ['x 3 1', 'y 2']);
    expect(shown(null, 'none'), ['2 3 1']);
  });

  listTest('a View tab saved before the column Changes existed does not show '
      'it and reads no sizes', (h) async {
    await h.mount();
    expectNone(find.text('Changes'));
    expect(git.measured, isEmpty);
    await pickIn(h.tester, 'columns', ['Changes']);
    expectOne(find.text('Changes'));
    expect(git.measured, [212, 218]);
  });

  listTest('filters picked one after another stay, and a late save selects no '
      'View tab', (h) async {
    await h.mount();
    final slow = h.core.holds['update_source_tab'] = Completer<void>();
    await pickIn(h.tester, 'filter', ['Review', 'Approved']);
    await pickIn(h.tester, 'filter', ['Checks', 'Failing']);
    await h.tap(find.text('Closed'));
    h.core.holds.clear();
    slow.complete();
    await h.tester.pumpAndSettle();
    expect(git.calls.last, 'list closed all');
    expect(h.core.tabsOf(.pullRequests).first.setup.filters, hasLength(3));
  });

  listTest(
    'a read of the View tabs that waited for one save does not take back '
    'the next one',
    (h) async {
      await h.mount();
      final first = h.core.holds['update_source_tab'] = Completer<void>();
      await pickIn(h.tester, 'filter', ['Review', 'Approved']);
      h.workspace.reread(h.core.source);
      await h.tester.pumpAndSettle();
      await pickIn(h.tester, 'filter', ['Checks', 'Failing']);
      final second = h.core.holds['update_source_tab'] = Completer<void>();
      first.complete();
      await h.tester.pumpAndSettle();
      await pickIn(h.tester, 'filter', ['State', 'Closed']);
      h.core.holds.clear();
      second.complete();
      await h.tester.pumpAndSettle();
      expect(h.core.tabsOf(.pullRequests).first.setup.filters, hasLength(3));
    },
  );

  test('a row closed while a new one arrives leaves the list', () async {
    git.listed = [prOf(1, 'A'), prOf(2, 'B'), prOf(3, 'C')];
    final list = boundList();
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
          <PullRequestSummary>[],
          [c, e],
          ['3', '5'],
          0,
        ),
        ('6 opened', [f, a], [b, c, e], ['1', '2', '3', '5'], 1),
        ('5 moved up, 6 opened', [f, e], [a, b, c], ['5', '1', '2', '3'], 1),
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
    const closed = RepositoryQuery(
      list: .pullRequests,
      filters: {'state': 'closed'},
    );
    git
      ..listed = [prOf(1, 'A'), prOf(2, 'B')]
      ..listNext = [const BridgeListCursor(key: 'page', cursor: 'next')];
    final list = boundList();
    await list.refresh(query);
    expect(list.hasMore, isTrue);

    git
      ..listed = [prOf(2, 'B'), prOf(8, 'H')]
      ..listReason = .unreachable;
    await list.refresh(closed);
    expect(list.hasMore, isFalse);

    git.listReason = null;
    await list.refresh(closed);
    expect(keysOf(list), ['2', '8']);
    expect(list.waitingCount, 0);

    git.listed = [prOf(1, 'A')];
    await (list.refresh(query), list.refresh(query)).wait;
    expect(keysOf(list), ['1']);
    expect(list.waitingCount, 0);
  });

  test(
    'a search that fails leaves the pages of the list before it loaded',
    () async {
      git
        ..listed = [prOf(1, 'A')]
        ..listNext = [const BridgeListCursor(key: 'page', cursor: 'next')]
        ..listedNext = [prOf(2, 'B')];
      final list = boundList();
      await list.refresh(query);
      await list.loadMore();
      git.listReason = .unreachable;
      await list.refresh(
        const RepositoryQuery(list: .pullRequests, search: 'x'),
      );
      git.listReason = null;
      await list.refresh(query);
      expect(keysOf(list), ['1', '2']);
      expect(list.hasMore, isFalse);
    },
  );

  test('a refresh whose later page fails keeps every row, and a new search '
      'reads one page again', () async {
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

    await list.refresh(const RepositoryQuery(list: .pullRequests, search: 'a'));
    expect(keysOf(list), ['1']);
    expect(list.problem, isNull);
    expect(list.hasMore, isTrue);
  });

  test('a Source pointed at another repository shows only that '
      'repository’s rows', () async {
    final list = RepositoryList();
    addTearDown(list.dispose);
    void bindTo(String name) => list.bind(
      RepositoryScope(
        reads,
        BridgeSourceRepository(owner: 'acme', name: name),
        'env-mac',
      ),
      onNotFound: () {},
    );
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
      git.listReason = .rateLimited;
      final list = RepositoryList(limitWait: const Duration(milliseconds: 1));
      addTearDown(list.dispose);
      list.bind(
        RepositoryScope(reads, watershedRepository, 'env-mac'),
        onNotFound: () {},
      );
      await list.refresh(query);
      await answerOutside('The end of the limit', () => !list.rateLimited);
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
    final list = cache.of('source-1/pullRequests/open')
      ..bind(
        RepositoryScope(reads, watershedRepository, 'env-mac'),
        onNotFound: () {},
      );
    await list.refresh(query);
    await list.refresh(query);
    expect(changes, 0);
    git.listProblems = ['GitHub is down'];
    await list.refresh(query);
    expect(cache.stuckSources.value, {'source-1'});
    expect(changes, 1);
  });

  listTest('a Source reads through its Read through host, never this Mac', (
    h,
  ) async {
    await h.mount(readThrough: 'env-build');
    expect(reads.checkedAt, isNotEmpty);
    expect(reads.checkedAt.toSet(), {'env-build'});
    expectOne(
      find.text(
        'Open-Equilibrium/watershed on GitHub · read through Build box',
      ),
    );
  });

  listTest('a Source without a Read through host reads through the host of '
      'its threads', (h) async {
    await h.mount();
    expect(reads.checkedAt.toSet(), {'env-mac'});
  });

  listTest('a Read through host that is offline says so and reads nothing', (
    h,
  ) async {
    reads.hosts.remove('env-build');
    await h.mount(readThrough: 'env-build');
    expect(reads.checkedAt, isEmpty);
    expectOne(find.textContaining('Can’t reach'));
  });

  listTest('a repository renamed on GitHub is followed once, on open', (
    h,
  ) async {
    reads.lookups['Open-Equilibrium/watershed'] = const GitHubRepositoryLookup(
      repository: GitHubRepository(
        nameWithOwner: 'Open-Equilibrium/watershed-tools',
        url: 'https://github.com/Open-Equilibrium/watershed-tools',
        sshUrl: 'git@github.com:Open-Equilibrium/watershed-tools.git',
        renamed: true,
      ),
    );
    await h.mount();
    expect(h.core.called('follow_repository_rename'), hasLength(1));
    final [followed] = h.core.sourcesOf(h.core.area);
    expect(followed.repository!.name, 'watershed-tools');
    await h.refresh();
    expect(reads.checkedNames.last, 'watershed-tools');
  });

  listTest('the rows are read while GitHub is asked about a rename', (h) async {
    final gate = reads.lookupGate = Completer<void>();
    await h.mount();
    expectOne(find.text('Fix login timeout'));
    gate.complete();
    await h.tester.pumpAndSettle();
  });

  listTest('a failed read of the host’s threads still shows the rows', (
    h,
  ) async {
    reads.threadsError = StateError('The host closed the connection');
    await h.mount();
    expectOne(find.text('Fix login timeout'));
  });

  listTest('the rows are read while the host’s threads are still read', (
    h,
  ) async {
    reads.threadsGate = Completer<void>();
    await h.mount();
    expectOne(find.text('Fix login timeout'));
    reads.threadsGate!.complete();
  });

  listTest('Refresh in the sidebar keeps the View tab and the open peek', (
    h,
  ) async {
    await h.mount();
    await h.tap(find.text('Closed'));
    await h.tap(find.text('Fix login timeout'));
    final calls = git.calls.length;
    h.workspace.reread(h.core.source);
    await h.tester.pumpAndSettle();
    expect(git.calls.skip(calls), contains('list closed all'));
    expect(git.calls.skip(calls), isNot(contains('list open all')));
    expectOne(find.byKey(const Key('repository peek')));
  });

  listTest('another Read through host keeps the View tab and closes the '
      'peek read through the old one', (h) async {
    await h.mount();
    await h.tap(find.text('Closed'));
    await h.tap(find.text('Fix login timeout'));
    await h.workspace.setReadThrough(h.core.source, 'env-build');
    await h.tester.pumpAndSettle();
    expect(reads.checkedAt.last, 'env-build');
    expect(git.calls.last, 'list closed all');
    expectNone(find.byKey(const Key('repository peek')));
  });

  listTest('a repository GitHub did not rename is not followed', (h) async {
    reads.lookups['Open-Equilibrium/watershed'] = const GitHubRepositoryLookup(
      repository: GitHubRepository(
        nameWithOwner: 'Open-Equilibrium/watershed',
        url: 'https://github.com/Open-Equilibrium/watershed',
        sshUrl: 'git@github.com:Open-Equilibrium/watershed.git',
        renamed: false,
      ),
    );
    await h.mount();
    expect(h.core.called('follow_repository_rename'), isEmpty);
  });

  listTest('a filter chosen on a View tab is saved on that tab, once', (
    h,
  ) async {
    await h.mount();
    await pickIn(h.tester, 'filter', ['Review', 'Approved']);

    expect(h.core.savedSetups, hasLength(1));
    final open = h.core.tabsOf(.pullRequests).first;
    expect(open.name, 'Open');
    expect(
      open.setup.filters.map((filter) => (filter.field, filter.value)),
      contains(('review', 'approved')),
    );
    expect(git.calls.last, 'list open all approved');
  });

  listTest('a sort chosen on a View tab is saved on that tab', (h) async {
    await h.mount();
    await h.tap(find.byKey(const Key('sort')));
    await h.tap(find.text('Title A–Z'));

    expect(h.core.savedSetups.single.sort, 'title');
  });

  listTest('a View tab sorts its pull requests by merge readiness and says '
      'what blocks each', (h) async {
    git
      ..listed = [
        prOf(1, 'Large', repository: 'o/r'),
        prOf(2, 'Broken', checksState: 'failing', repository: 'o/r'),
        prOf(3, 'Small', repository: 'o/r'),
      ]
      ..sizes[1] = const LineCount(added: 90, removed: 10)
      ..sizes[3] = const LineCount(added: 1, removed: 0);
    await h.mount(
      tabs: [
        const BridgeSourceTab(
          id: '',
          list: .pullRequests,
          name: 'Open',
          setup: BridgeSourceTabSetup(
            filters: [],
            hidden: ['changes'],
            order: [],
          ),
        ),
      ],
    );
    expect(git.measured, isEmpty);
    await h.tap(find.byKey(const Key('sort')));
    await h.tap(find.text('Merge readiness'));
    expect(h.core.savedSetups.single.sort, 'ready');
    expect(git.measured, [1, 2, 3]);
    final tops = [
      for (final number in [3, 1, 2]) h.tester.getTopLeft(rowOf(number)).dy,
    ];
    expect(tops, [...tops]..sort());
    expectOne(find.text('Checks failing'));
    expect(find.text('Ready to merge'), findsNWidgets(2));
  });

  test('issues sorted by number count up', () {
    final rows = [
      for (final number in [100, 9, 10]) IssueRow(_issue(number, 'Issue')),
    ]..sort((a, b) => compareRows('number', a, b));
    expect([for (final row in rows) row.target.item], ['9', '10', '100']);
  });

  listTest('a column hidden on a View tab is saved on that tab', (h) async {
    await h.mount();
    await pickIn(h.tester, 'columns', ['Checks']);

    expect(h.core.savedSetups.single.hidden, ['checks']);
    expectNone(find.text('Checks'));
  });

  listTest('a View tab opens with the filter, sort and hidden columns it '
      'saved', (h) async {
    await h.mount(
      tabs: [
        BridgeSourceTab(
          id: '',
          list: .pullRequests,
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
    expectNone(find.text('Checks'));
  });

  listTest('an Issues Filter menu offers the labels and assignees of the '
      'loaded issues', (h) async {
    git.issueListing = issuesOf([
      _issue(
        97,
        'Export breaks on commas',
        labels: ['bug'],
        assignees: ['ana'],
      ),
    ]);
    await h.mount(list: .issues, tabs: _issueTabs());
    await pickIn(h.tester, 'filter', ['Labels']);
    expect(find.text('bug'), findsNWidgets(2));
    await closeMenu(h.tester);
    await pickIn(h.tester, 'filter', ['Assignee']);
    expect(find.text('ana'), findsNWidgets(2));
  });

  listTest('a label chosen for an Issues View tab is saved on it and sent '
      'to GitHub', (h) async {
    git.issueListing = issuesOf([
      _issue(97, 'Export breaks on commas', labels: ['bug']),
    ]);
    await h.mount(list: .issues, tabs: _issueTabs());
    await pickIn(h.tester, 'filter', ['Labels', 'bug']);

    expect(h.core.savedSetups.single.filters, [
      const BridgeSourceFilter(field: 'state', value: 'open'),
      const BridgeSourceFilter(field: 'labels', value: 'bug'),
    ]);
    expect(git.calls, contains('issues open all labels=bug'));
  });

  listTest('Mentioning me is an involvement filter on the Issues list', (
    h,
  ) async {
    await h.mount(list: .issues, tabs: _issueTabs());
    await pickIn(h.tester, 'filter', ['Involvement', 'Mentioning me']);

    expect(git.calls.last, 'issues open mentioned');
  });

  listTest('the Threads column names the threads linked to each issue', (
    h,
  ) async {
    git.issueListing = issuesOf([_issue(97, 'Export breaks on commas')]);
    git.issueThreadList = const [
      IssueThread(
        id: 'thread-1',
        projectId: '/work/watershed',
        title: 'Fix the CSV export',
        archived: false,
        settled: false,
      ),
    ];
    await h.mount(list: .issues, tabs: _issueTabs());

    expect(git.calls, contains('issue 97 threads'));
    expectOne(find.text('Fix the CSV export'));
  });

  listTest('an issue’s threads are read once while its rows are kept; '
      'Refresh reads them again', (h) async {
    git.issueListing = issuesOf([
      _issue(97, 'Export breaks on commas'),
      _issue(98, 'Typo'),
    ]);
    int threadReads() =>
        git.calls.where((call) => call.endsWith(' threads')).length;
    await h.mount(list: .issues, tabs: _issueTabs());
    expect(threadReads(), 2);

    await h.tester.pump(const Duration(minutes: 5));
    await h.tester.pumpAndSettle();
    expect(threadReads(), 2);

    await h.refresh();
    expect(threadReads(), 4);
  });

  listTest('issue threads are read for the rows on screen first', (h) async {
    git.issueListing = issuesOf([
      for (var n = 1; n <= 50; n++) _issue(n, 'Issue $n'),
    ]);
    await h.mount(list: .issues, tabs: _issueTabs());

    final read = git.calls.where((call) => call.endsWith(' threads')).toList();
    expect(read, contains('issue 1 threads'));
    expect(read, isNot(contains('issue 50 threads')));
  });

  listTest('the Branches list names its rows branches', (h) async {
    git.remoteBranchList = const [];
    await h.mount(list: .branches, tabs: [sourceTabOf(.branches, 'All')]);
    expectOne(find.text('Search branches'));
    expectOne(find.text('No branches yet.'));
  });

  listTest('a With pull request tab lists only the branches with one', (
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
        pullRequest: PullRequestSummary(
          authored: false,
          conflicting: false,
          created: '',
          labels: [],
          repository: 'owner/repo',
          reviewRequested: false,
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
      list: .branches,
      tabs: [
        sourceTabOf(.branches, 'With pull request', [('pull_request', 'with')]),
      ],
    );
    expectNone(find.text('main'));
    expectOne(find.text('feat/rate-limit-headers'));
  });

  listTest('a row reads its summary once, then its cells read their columns', (
    h,
  ) async {
    await h.mount();
    expectOne(
      find.bySemanticsLabel(
        RegExp(
          r'^Pull request 212, Fix login timeout, open, approved, checks passing, by octo, updated .+ ago$',
        ),
      ),
    );
    expect(
      find.bySemanticsLabel(RegExp(r'^Checks\s+Passing$')),
      findsNWidgets(2),
    );
  });

  listTest('the grid is named by its list, View tab, row count and refresh', (
    h,
  ) async {
    await h.mount();
    expectOne(
      find.bySemanticsLabel('Pull requests, Open, 2 rows, refreshed just now'),
    );
  });

  listTest('View tabs read their position and whether they are selected', (
    h,
  ) async {
    await h.mount();
    expectOne(find.bySemanticsLabel('Open, View tab 1 of 3, selected'));
    expectOne(find.bySemanticsLabel('Reviewing, View tab 2 of 3'));
  });

  listTest('the selected View tab opens its menu on a click or as a '
      'button, and Rename renames it in place', (h) async {
    final handle = h.tester.ensureSemantics();
    await h.mount();
    h.tester.semantics.tap(
      find.semantics.byLabel('Open, View tab 1 of 3, selected'),
    );
    await h.tester.pumpAndSettle();
    expectOne(find.text('Copy link'));
    expectOne(find.text('Delete tab'));
    await h.tap(find.text('Rename'));
    await h.tester.enterText(find.byKey(const Key('view name')), 'Mine');
    await h.tester.testTextInput.receiveAction(.done);
    await h.tester.pumpAndSettle();

    expect(
      [for (final tab in h.core.tabsOf(.pullRequests)) tab.name],
      ['Mine', 'Reviewing', 'Closed'],
    );
    expectOne(find.text('Mine'));
    expect(git.calls.where((call) => call.startsWith('list')), hasLength(1));
    handle.dispose();
  });

  listTest('Delete tab removes a View tab and shows its neighbor', (h) async {
    await h.mount();
    await h.tester.tap(find.text('Reviewing'), buttons: kSecondaryButton);
    await h.tester.pumpAndSettle();
    await h.tap(find.text('Delete tab'));

    expect(
      [for (final tab in h.core.tabsOf(.pullRequests)) tab.name],
      ['Open', 'Closed'],
    );
    expectOne(find.bySemanticsLabel('Open, View tab 1 of 2, selected'));
  });

  listTest('a View tab dragged onto another takes its place', (h) async {
    await h.mount();
    await h.tester.timedDrag(
      find.text('Closed'),
      h.tester.getCenter(find.text('Open')) -
          h.tester.getCenter(find.text('Closed')),
      const Duration(milliseconds: 300),
    );
    await h.tester.pumpAndSettle();

    expect(
      [for (final tab in h.core.tabsOf(.pullRequests)) tab.name],
      ['Closed', 'Open', 'Reviewing'],
    );
  });

  listTest('a checks cell shows the rollup glyph the pull request page '
      'shows', (h) async {
    git.listed = [prOf(230, 'Slow tests', checksState: 'pending')];
    await h.mount();
    final (icon, _) = rollupIcon('pending', .light);
    final row = rowOf(230);
    expect(
      inside(row, find.byIcon(icon)),
      findsNWidgets(2),
      reason: 'the Status and the Checks cell',
    );
    expectOne(inside(row, find.text('Pending')));
    expectOne(inside(row, find.text('Checks running')));
  });

  listTest('the list title is the page heading', (h) async {
    await h.mount();
    expect(
      h.tester
          .getSemantics(find.bySemanticsLabel('Pull requests'))
          .flagsCollection
          .isHeader,
      isTrue,
    );
  });

  listTest('a wait for new rows is a live region', (h) async {
    await h.mount();
    git.listed = [
      prOf(215, 'Add CSV export'),
      prOf(212, 'Fix login timeout'),
      prOf(218, 'Rate limit headers'),
    ];
    await h.refresh();
    final chip = h.tester.getSemantics(
      find.bySemanticsLabel('1 new pull request'),
    );
    expect(chip.flagsCollection.isLiveRegion, isTrue);
  });

  listTest('a refresh the person asks for announces what it read', (h) async {
    final announced = heardAnnouncements();
    await h.mount();
    expect(announced, isEmpty);
    await h.refresh();
    expect(announced, ['Read 2 pull requests']);
  });

  listTest('Tab reaches the new rows chip before the rows', (h) async {
    await h.mount();
    git.listed = [
      prOf(215, 'Add CSV export'),
      prOf(212, 'Fix login timeout'),
      prOf(218, 'Rate limit headers'),
    ];
    await h.refresh();
    await h.tap(find.byKey(const Key('repository search')));
    final reached = <Key?>[];
    for (var step = 0; step < 60 && reached.isEmpty; step++) {
      await h.tester.sendKeyEvent(.tab);
      await h.tester.pump();
      final focus = FocusManager.instance.primaryFocus?.context;
      final stop = focus?.findAncestorWidgetOfExactType<InkWell>()?.key;
      if (stop == const Key('new rows') || stop is ValueKey<RowTarget>) {
        reached.add(stop);
      }
    }
    expect(reached.first, const Key('new rows'));
  });

  listTest('+ on Issues offers the issue views saved on this device, each '
      'becoming a View tab once', (h) async {
    issueViews.restore({
      'seeded': true,
      'views': [
        {
          'name': 'Mine',
          'filters': {
            'state': 'all',
            'involvement': 'assigned',
            'assignee': 'akim',
            'query': 'stays here',
          },
        },
      ],
    });
    addTearDown(() => issueViews.restore(null));
    await h.mount(
      list: .issues,
      tabs: [
        sourceTabOf(.issues, 'Open', [('state', 'open')]),
      ],
    );
    await h.tap(find.byKey(const Key('view add')));
    expectOne(find.text('Saved on this device'));
    await h.tap(find.text('Mine'));

    final added = h.core.tabsOf(.issues).last;
    expect(added.name, 'Mine');
    expect(added.list, BridgeSourceList.issues);
    expect(
      {for (final filter in added.setup.filters) filter.field: filter.value},
      {'state': 'all', 'involvement': 'assigned', 'assignee': 'akim'},
    );
    await h.tap(find.byKey(const Key('view add')));
    expectNone(find.text('Saved on this device'));
    expect(git.calls.where((call) => call.startsWith('issues')), hasLength(2));
  });
  testWidgets('a repository that is gone or not visible offers Change '
      'repository… and Remove Source…, which the page hands to its owner', (
    tester,
  ) async {
    var changed = 0;
    var removed = 0;
    git.listReason = .notFound;
    final core = CoreRepository(tabs: _pullTabs());
    final workspace = WorkspaceState(core.bridge);
    addTearDown(workspace.dispose);
    final session = SessionState(FakeAgentHost());
    addTearDown(session.dispose);
    await mountRepositoryList(
      tester,
      workspace,
      core.page(),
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
