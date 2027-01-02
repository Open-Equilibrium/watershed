import 'dart:async';

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/third_party/liquid_core.dart';
import 'package:liquid/src/rust/api/git.dart';
import 'package:liquid/src/rust/api/source.dart';
import 'package:liquid/src/rust/third_party/meta_harness_core.dart';
import 'package:liquid/src/workspace/device_views.dart';
import 'package:liquid/src/workspace/list_place.dart';
import 'package:liquid/src/workspace/repository_rows.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'fake_backend.dart';
import 'focus_kit.dart';
import 'messages_issues_test.dart' show issueOf;
import 'messages_kit.dart' show pickIn;
import 'repository_kit.dart';
import 'steps_kit.dart';

List<BridgeSourceTab> _pullTabs() => [
  sourceTabOf(.pullRequests, 'Open', [('state', 'open')]),
  sourceTabOf(.pullRequests, 'Reviewing', [('involvement', 'reviewing')]),
  sourceTabOf(.pullRequests, 'Closed', [('state', 'closed')]),
];

const query = RepositoryQuery(list: .pullRequests);

class _Harness(final WidgetTester tester, final FakeReads reads) {
  late final CoreRepository core;
  late final WorkspaceState workspace;

  Future<void> mount({
    BridgeSourceList list = .pullRequests,
    List<BridgeSourceTab>? tabs,
  }) async {
    core = CoreRepository(tabs: tabs ?? _pullTabs());
    workspace = WorkspaceState(core.bridge);
    addTearDown(workspace.dispose);
    await mountRepositoryList(
      tester,
      workspace,
      core.page(list: list),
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
        final h = _Harness(tester, reads);
        await run(h);
        await h.unmount();
      });

  listTest('a View tab’s filters are the query the checkout receives', (
    h,
  ) async {
    await h.mount();
    expect(git.calls.last, 'list open all');
    expect(
      find.bySemanticsLabel(RegExp(r'^Checks\s+Passing$')),
      findsNWidgets(2),
    );
    await h.tap(find.text('Reviewing'));
    expect(git.calls.last, 'list open reviewing');
    await h.tap(find.text('Closed'));
    expect(git.calls.last, 'list closed all');
  });

  listTest('a rate limit blocks refresh', (h) async {
    git.listReason = .rateLimited;
    await h.mount();
    expectTextWith('rate limit');
    git.listReason = null;
    git.listed = [prOf(215, 'Blocked refresh')];
    await h.refresh();
    expectNoText('Blocked refresh');
    expectNoText('1 new pull request');
  });

  listTest('a refresh after Load more keeps the loaded rows and their '
      'place, and puts new rows in front', (h) async {
    git.listNext = [const BridgeListCursor(key: 'page', cursor: 'next')];
    git.listedNext = [prOf(190, 'Older work')];
    await h.mount();
    await h.tap(find.text('Load more pull requests'));
    await h.refresh();
    expectTexts(['Older work'], none: ['Load more pull requests']);
    git.listed = [prOf(215, 'Add CSV export'), ...git.listed];
    await h.refresh();
    await h.tap(find.text('1 new pull request'));
    expectTexts(['Add CSV export', 'Older work']);
  });

  RepositoryList boundList() {
    final list = RepositoryList();
    addTearDown(list.dispose);
    return list..bind(
      RepositoryScope(reads, watershedRepository, 'env-mac'),
      onNotFound: () {},
    );
  }

  testWidgets('automatic refresh uses the filter chosen during a rate limit', (
    tester,
  ) async {
    final list = boundList()..watch(true);
    git.listReason = .rateLimited;
    await list.refresh(query);
    git.listReason = null;
    await list.refresh(
      const RepositoryQuery(list: .pullRequests, filters: {'state': 'closed'}),
    );
    expect(git.calls.last, 'list open all');
    await tester.pump(list.limitWait);
    await tester.pump(list.interval);
    expect(git.calls.last, 'list closed all');
    list.watch(false);
  });

  test(
    'branches appear before disputed pull request links are ready',
    () async {
      final list = boundList();
      final pending = git.gates['branchLinks'] = Completer<void>();
      final pull = git.listed.first;
      git.remoteBranchList = [
        BridgeRemoteBranch(
          name: pull.head,
          shown: pull.head,
          remote: 'origin',
          default_: false,
        ),
      ];
      await list.refresh(const RepositoryQuery(list: .branches));
      expect(list.rows.single.title, pull.head);
      expect(list.rows.single.url, isEmpty);
      pending.complete();
      await Future<void>.delayed(Duration.zero);
      expect(list.rows.single.url, pull.url);
      final late = git.gates['branchLinks'] = Completer<void>();
      await list.refresh(
        const RepositoryQuery(
          list: .branches,
          filters: {'pull_request': 'with'},
        ),
      );
      expect(list.rows, isEmpty);
      late.complete();
      await Future<void>.delayed(Duration.zero);
      expect(list.rows.single.url, pull.url);
      final stale = git.gates['branchLinks'] = Completer<void>();
      await list.refresh(const RepositoryQuery(list: .branches));
      git.failures['branchLinks'] = StateError('unreachable');
      await list.refresh(const RepositoryQuery(list: .branches));
      stale.complete();
      await Future<void>.delayed(Duration.zero);
      expect(list.rows.single.url, isEmpty);
    },
  );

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

  listTest('show changes on an older tab, sort by title and hide checks', (
    h,
  ) async {
    await h.mount();
    expectNoText('Changes');
    await pickIn(h.tester, 'columns', ['Changes']);
    expectText('Changes');
    await h.tap(keyed('sort'));
    await h.tap(find.text('Title A–Z'));
    expect(h.core.savedSetups.last.sort, 'title');
    await pickIn(h.tester, 'columns', ['Checks']);
    expect(h.core.savedSetups.last.hidden, ['checks']);
    expectNoText('Checks');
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

  test('a Source pointed at another repository shows only that '
      'repository’s rows', () async {
    final list = RepositoryList(limitWait: .zero);
    addTearDown(list.dispose);
    void bindTo(String name) => list.bind(
      RepositoryScope(
        reads,
        SourceRepository(owner: 'acme', name: name),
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
    git.listReason = .rateLimited;
    await list.refresh(query);
    expect(list.rateLimited, isFalse);
  });

  test('a read that fails marks its Source as stuck', () async {
    final cache = RepositoryCache();
    addTearDown(cache.dispose);
    final list = cache.of('source-1/pullRequests/open')
      ..bind(
        RepositoryScope(reads, watershedRepository, 'env-mac'),
        onNotFound: () {},
      );
    git.listProblems = ['GitHub is down'];
    await list.refresh(query);
    expect(cache.stuckSources.value, {'source-1'});
  });

  listTest('a Source without a Read through host reads through the host of '
      'its threads', (h) async {
    reads.threadsError = StateError('The host closed the connection');
    await h.mount();
    expect(reads.checkedAt.toSet(), {'env-mac'});
    expectOne(find.text('Fix login timeout'));
    reads.hasCheckout = false;
    await h.refresh();
    expectOne(find.textContaining('No checkout here'));
    final notice = find.byKey(const Key('repository notice'));
    final spoken = h.tester.getSemantics(notice).flagsCollection;
    expect(spoken.isLiveRegion, isTrue);
  });

  listTest('another Read through host keeps the View tab and closes the '
      'peek read through the old one', (h) async {
    await h.mount();
    await h.tap(find.text('Closed'));
    await h.tap(find.text('Fix login timeout'));
    final key = '${h.core.source}/pullRequests/${h.core.tab('Closed')}';
    final before = h.workspace.repositoryLists.of(key);
    await h.workspace.setReadThrough(h.core.source, 'env-build');
    await h.tester.pumpAndSettle();
    expect(reads.checkedAt.last, 'env-build');
    expect(git.calls.last, 'list closed all');
    expectNone(find.byKey(const Key('repository peek')));
    expect(h.workspace.repositoryLists.of(key), isNot(same(before)));
    await h.workspace.setReadThrough(h.core.source, 'env-gone');
    await h.tester.pumpAndSettle();
    expect(reads.checkedAt.last, 'env-build');
  });

  listTest('a filter chosen on a View tab is saved on that tab', (h) async {
    await h.mount();
    await pickIn(h.tester, 'filter', ['Review', 'Approved']);

    final open = h.core.tabsOf(.pullRequests).first;
    expect(open.name, 'Open');
    expect(
      open.setup.filters.map((filter) => (filter.field, filter.value)),
      contains(('review', 'approved')),
    );
    expect(git.calls.last, 'list open all approved');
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

  listTest('a gone repository drops the rows of every View tab', (h) async {
    await h.mount();
    await h.tap(find.text('Reviewing'));
    git.listed = [];
    git.listReason = .notFound;
    await h.refresh();
    expect(h.workspace.repositoryLists.of(h.openList).rows, isEmpty);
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

  listTest('a saved issue view becomes a View tab with its filters', (h) async {
    issueViews.restore({
      'views': [
        {
          'name': 'Akim’s',
          'filters': {'assignee': 'akim'},
        },
      ],
    });
    addTearDown(() => issueViews.restore(null));
    await h.mount(list: .issues);
    await h.tap(find.byKey(const Key('view add')));
    await h.tap(find.text('Akim’s'));
    expect([
      for (final filter in h.core.tabsOf(.issues).last.setup.filters)
        (filter.field, filter.value),
    ], contains(('assignee', 'akim')));
  });
  testWidgets('a repository that is gone or not visible offers Change '
      'repository… and Move to Trash, which the page hands to its owner', (
    tester,
  ) async {
    var changed = 0;
    var removed = 0;
    git.listReason = .notFound;
    final core = CoreRepository(tabs: _pullTabs());
    final workspace = WorkspaceState(core.bridge);
    addTearDown(workspace.dispose);
    await mountRepositoryList(
      tester,
      workspace,
      core.page(),
      reads: reads,
      onChangeRepository: () => changed++,
      onRemoveSource: () => removed++,
    );
    await tester.tap(find.text('Change repository…'));
    await tap(tester, find.text('Move to Trash'));
    expect((changed, removed), (1, 1));
  });

  test('a list drops closed rows, late pages and another search’s next '
      'page', () async {
    final list = RepositoryList();
    addTearDown(list.dispose);
    list.bind(
      RepositoryScope(reads, watershedRepository, 'env-mac'),
      onNotFound: () {},
    );
    List<int?> keys() => [for (final row in list.rows) numberOf(row)];
    await list.refresh(query);
    git.listed = [prOf(212, 'Fix login timeout')];
    await list.refresh(query);
    expect(keys(), [212]);

    git.listNext = [const BridgeListCursor(key: 'page', cursor: 'next')];
    git.listedNext = [prOf(190, 'Older work')];
    await list.refresh(query);
    final more = git.gates['listMore'] = Completer<void>();
    final stale = list.loadMore();
    await list.refresh(query);
    more.complete();
    await stale;
    expect(keys(), [212]);
    await list.loadMore();

    git.listReason = .unreachable;
    await list.refresh(const RepositoryQuery(list: .pullRequests, search: 'x'));
    expect(list.hasMore, isFalse);
    git.listReason = null;
    await list.refresh(query);
    expect(keys(), [212, 190]);
    git.listedNext = [prOf(5, 'Filled in')];
    await list.refresh(query);
    expect(keys(), [212, 5]);
  });

  for (final (name, renamed) in const [
    ('watershed-tools', true),
    ('watershed', false),
  ]) {
    listTest('the Source follows the repository name $name', (h) async {
      reads.lookups['Open-Equilibrium/watershed'] = GitHubRepositoryLookup(
        repository: GitHubRepository(
          nameWithOwner: 'Open-Equilibrium/$name',
          url: 'https://github.com/Open-Equilibrium/$name',
          sshUrl: 'git@github.com:Open-Equilibrium/$name.git',
          renamed: renamed,
        ),
      );
      await h.mount();
      final [source] = h.core.sourcesOf(h.core.area);
      expect(source.repository!.name, name);
    });
  }

  listTest('an Issues View tab sends its label to GitHub', (h) async {
    git.issueListing = issuesOf([
      issueOf(
        number: 97,
        title: 'Export',
        project: '/work/watershed',
        projectTitle: 'watershed',
        scope: 'Open-Equilibrium/watershed',
      ),
    ]);
    git.issueThreadList = const [
      IssueThread(
        id: 'thread-1',
        projectId: '/work/watershed',
        title: 'Fix the CSV export',
        archived: false,
        settled: false,
      ),
    ];
    await h.mount(
      list: .issues,
      tabs: [
        sourceTabOf(.issues, 'Bugs', [('labels', 'bug')]),
      ],
    );
    expect(git.calls, contains('issues open all labels=bug'));
    expectOne(find.text('Fix the CSV export'));
  });

  listTest('a View tab is dragged to the front and another renamed', (h) async {
    await h.mount();
    List<String> names() => [
      for (final tab in h.core.tabsOf(.pullRequests)) tab.name,
    ];
    await h.tester.timedDrag(
      find.text('Closed'),
      h.tester.getCenter(find.text('Open')) -
          h.tester.getCenter(find.text('Closed')),
      const Duration(milliseconds: 300),
    );
    await h.tester.pumpAndSettle();
    expect(names(), ['Closed', 'Open', 'Reviewing']);

    await h.tester.tap(find.text('Open'), buttons: kSecondaryButton);
    await h.tester.pumpAndSettle();
    await h.tap(find.text('Rename'));
    await h.tester.enterText(find.byKey(const Key('view name')), 'Mine');
    await h.tester.testTextInput.receiveAction(.done);
    await h.tester.pumpAndSettle();
    expect(names(), ['Closed', 'Mine', 'Reviewing']);
  });
}
