import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/issue_views.dart';
import 'package:liquid/src/agent/issues_page.dart';
import 'package:liquid/src/rust/api/git.dart';
import 'package:liquid/src/rust/api/handoff.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/workspace/markdown_view.dart';

import 'fake_backend.dart';
import 'focus_kit.dart';

const _problem =
    'Meta-Harness speaks API version 1; this client needs 2. Restart Meta-Harness, or update whichever side is older.';

final crash = issueOf(number: 7, title: 'Crash on start');

BridgeIssueSummary issueOf({
  required int number,
  required String title,
  String state = 'open',
  String? host,
  String project = 'project-1',
  String projectTitle = 'acme-api',
}) => BridgeIssueSummary(
  reference: BridgeIssueRef(
    projectId: project,
    tracker: host == null || host == 'github.com' ? 'github' : 'gitlab',
    host: host ?? 'github.com',
    scope: 'owner/repo',
    key: '$number',
  ),
  projectTitle: projectTitle,
  displayKey: '#$number',
  title: title,
  url:
      'https://github.com/owner/repo/issues/$number${host == null ? '' : '?$host'}',
  state: state,
  stateName: state == 'open' ? 'Open' : 'Closed',
  author: 'octo',
  updated: '2026-11-16T10:00:00.000Z',
  labels: const ['bug'],
  assignees: const ['ana'],
  comments: 3,
);

BridgeIssueListing listingOf(List<BridgeIssueSummary> issues) =>
    BridgeIssueListing(
      issues: issues,
      problems: const [],
      projects: const [
        BridgeIssueProject(id: 'project-1', title: 'acme-api'),
        BridgeIssueProject(id: 'project-2', title: 'web'),
      ],
      scopes: const [
        BridgeIssueScope(
          projectId: 'project-1',
          tracker: 'github',
          host: 'github.com',
          scope: 'owner/repo',
        ),
      ],
      trackers: const [],
      nextCursors: const [],
    );

BridgeIssueDetail detailOf({
  BridgeIssueSummary? summary,
  String? cursor,
  String body = 'It crashes when the app starts.',
  List<String> added = const [],
  List<BridgeIssueComment>? comments,
  bool react = false,
  bool audiences = false,
  List<BridgeReaction>? reactions,
  List<BridgeReaction> commentReactions = const [],
}) => BridgeIssueDetail(
  summary: summary ?? crash,
  body: body,
  comments:
      comments ??
      [
        BridgeIssueComment(
          id: 'c1',
          author: 'bo',
          body: 'Same here.',
          at: '2026-11-15T10:00:00.000Z',
          internal: false,
          reactions: commentReactions,
        ),
      ],
  commentsCursor: cursor,
  commentsUnavailable: false,
  events: const [
    BridgeIssueEvent(
      id: 'e1',
      kind: 'labeled',
      actor: 'ana',
      at: '2026-11-15T11:00:00.000Z',
      detail: 'bug',
    ),
  ],
  linked: const [
    BridgeIssueLinkedPullRequest(
      repository: 'owner/repo',
      number: 9,
      title: 'Fix the crash',
      url: 'https://github.com/owner/repo/pull/9',
      state: 'open',
      draft: false,
      closes: true,
    ),
  ],
  states: const [
    BridgeIssueChoice(value: 'Open', shown: 'Open'),
    BridgeIssueChoice(value: 'Closed', shown: 'Closed'),
  ],
  rawTitle: summary?.title ?? 'Crash on start',
  rawBody: body,
  labels: [
    const BridgeIssueChoice(
      value: 'good\u200dfirst',
      shown: 'good<U+200D>first',
    ),
    for (final label in added) BridgeIssueChoice(value: label, shown: label),
  ],
  assignees: const [],
  canComment: true,
  canEdit: true,
  canLabel: true,
  canAssign: true,
  canSetState: true,
  canReact: react,
  commentAudiences: audiences,
  reactions: reactions,
);

BridgeIssueCandidates labelChoices(List<String> labels) =>
    BridgeIssueCandidates(
      labels: [
        for (final label in labels)
          BridgeIssueChoice(value: label, shown: label),
      ],
      assignees: const [],
      truncated: false,
    );

void main() {
  setUp(() {
    ChatMarkdown.read = (text) => plainMarkdown(text, true);
    issueViews
      ..value = const []
      ..remembered = const IssueFilters();
  });

  late SessionState state;

  Future<FakeGit> pumpPage(
    WidgetTester tester, {
    BridgeIssueListing? listing,
    Completer<void>? gate,
    bool repository = true,
    String? root = acmeRoot,
    List<BridgeHostProject> gitProjects = const [acmeGitLabProject],
    Object? gitProjectsError,
  }) async {
    final git = FakeGit(
      status: gitStatusOf(repository: repository, provider: null),
    )..issueListing = listing ?? listingOf(const []);
    if (gate != null) git.gates['issues'] = gate;
    state = SessionState(
      FakeAgentHost(git: git)
        ..gitProjectList = gitProjects
        ..gitProjectsError = gitProjectsError,
    )..chooseStartRoot(root);
    addTearDown(state.dispose);
    await pumpApp(
      tester,
      Scaffold(
        body: IssuesPage(state: state, onClose: () {}),
      ),
      size: const Size(1000, 1200),
    );
    return git;
  }

  const olderComments = BridgeIssueCommentPage(
    comments: [
      BridgeIssueComment(
        id: 'c0',
        author: 'cy',
        body: 'First report.',
        at: '2026-11-14T10:00:00.000Z',
        internal: false,
        reactions: [],
      ),
    ],
  );

  Future<FakeGit> openCrash(
    WidgetTester tester, {
    BridgeIssueDetail? detail,
    List<String> labels = const [],
    BridgeIssueCommentPage? older,
  }) async {
    final git = await pumpPage(tester, listing: listingOf([crash]));
    git
      ..issueDetail = detail ?? detailOf()
      ..issueChoices = labelChoices(labels)
      ..issuePage = older ?? git.issuePage;
    await tap(tester, find.text('Crash on start'));
    return git;
  }

  Future<void> pick(WidgetTester tester, String menu, List<String> path) async {
    await tap(tester, find.byKey(Key(menu)));
    for (final label in path) {
      await tap(tester, find.text(label).last);
    }
  }

  testWidgets('the list asks for the open thread\'s project in a Git thread '
      'and for all projects of its agent host otherwise', (tester) async {
    final inGit = await pumpPage(tester);
    expect(inGit.issueProjects, [acmeRoot]);
    await tester.pumpWidget(const SizedBox.shrink());

    final outside = await pumpPage(tester, repository: false);
    expect(outside.issueProjects, [null]);
  });

  testWidgets('a comment typed for an issue never reaches another agent host '
      'at its address', (tester) async {
    final git = await pumpPage(tester, root: null, listing: listingOf([crash]));
    git.issueDetail = detailOf();
    await tap(tester, find.text('Crash on start'));
    final field = find.byKey(const Key('issue comment'));
    String typed() => tester.widget<TextField>(field).controller!.text;
    await tester.enterText(field, 'For A only');
    final other = FakeAgentHost()
      ..environment = 'other-env'
      ..gitProjectList = [acmeGitLabProject];
    other.gitBackend
      ..issueListing = listingOf([crash])
      ..issueDetail = detailOf();
    await state.addHost(null, other);
    await tester.pumpAndSettle();
    await tap(tester, find.byTooltip('Refresh issue'));
    await tap(tester, find.text('Comment'));
    expect(other.gitBackend.calls, isEmpty);
    expect(typed(), 'For A only');

    state.newSession();
    await tap(tester, find.byTooltip('Back to the list'));
    await tap(tester, find.byTooltip('Refresh issues'));
    await tap(tester, find.text('Crash on start'));
    expect(typed(), isEmpty);
    await typeInto(tester, field, 'For B');
    await tap(tester, find.text('Comment'));
    expect(other.gitBackend.calls, contains('issue 7 comment For B'));
  });

  testWidgets('a comment on an issue of the open project is posted once its '
      'agent host has reconnected', (tester) async {
    final git = await pumpPage(tester, listing: listingOf([crash]));
    git.issueDetail = detailOf();
    await tap(tester, find.text('Crash on start'));
    await typeInto(tester, find.byKey(const Key('issue comment')), 'Seen');
    final again = FakeAgentHost();
    again.gitBackend
      ..issueListing = listingOf([crash])
      ..issueDetail = detailOf();
    await state.addHost(null, again);
    await tester.pumpAndSettle();
    await tap(tester, find.byTooltip('Refresh issue'));
    await tap(tester, find.text('Comment'));
    expect(again.gitBackend.calls, contains('issue 7 comment Seen'));
  });

  testWidgets('an issue opened on the start page without a project is read, '
      'commented on and shows its linked threads', (tester) async {
    final git = await pumpPage(tester, root: null, listing: listingOf([crash]));
    git
      ..issueDetail = detailOf()
      ..issueThreadList = [
        const BridgeIssueThread(
          id: 'thread-1',
          projectId: 'project-1',
          title: 'Fix the crash',
          archived: false,
          settled: false,
        ),
      ];
    await tap(tester, find.text('Crash on start'));
    expect(git.calls, contains('issue 7 threads'));
    await typeInto(tester, find.byKey(const Key('issue comment')), 'On it.');
    await tap(tester, find.text('Comment'));
    expect(git.calls, contains('issue 7 comment On it.'));
  });

  testWidgets('the list asks T3 across the host\'s projects and narrows it '
      'with T3\'s state, involvement, sort, label, assignee and project '
      'filters', (tester) async {
    final git = await pumpPage(tester, listing: listingOf([crash]));
    git.issueChoices = const BridgeIssueCandidates(
      labels: [
        BridgeIssueChoice(value: 'bug', shown: 'bug'),
        BridgeIssueChoice(value: 'perf', shown: 'perf'),
      ],
      assignees: [BridgeIssueChoice(value: 'ana', shown: 'ana')],
      truncated: false,
    );
    expect(git.calls.first, 'issues open all');
    expectOne(find.textContaining('acme-api'));
    await pick(tester, 'issue filters', ['State', 'Closed']);
    expect(git.calls.last, 'issues closed all');
    await pick(tester, 'issue filters', ['Involvement', 'Assigned to me']);
    expect(git.calls.last, 'issues closed assigned');
    await pick(tester, 'issue filters', ['Labels', 'perf']);
    expect(git.calls.last, 'issues closed assigned labels=perf');
    await pick(tester, 'issue filters', ['Assignee', 'ana']);
    expect(git.calls.last, endsWith('assignee=ana'));
    await pick(tester, 'issue sort', ['Newest']);
    expect(git.calls.last, endsWith('sort=created'));
    await pick(tester, 'issue projects', ['web']);
    expect(git.calls.last, endsWith('hidden=project-2'));
  });

  testWidgets('an empty list says so in T3\'s words, and a tracker that cannot '
      'be read says why', (tester) async {
    final git = await pumpPage(
      tester,
      listing: BridgeIssueListing(
        issues: const [],
        problems: const ['No token.'],
        projects: listingOf(const []).projects,
        scopes: const [],
        trackers: const [],
        nextCursors: const [],
      ),
    );
    expectOne(find.text('No issues under these filters.'));
    expectOne(find.text('No token.'));
    await tester.enterText(find.byKey(const Key('issues search')), 'crash');
    await tester.pumpAndSettle();
    expect(git.calls.last, 'issues open all crash');
    expectOne(find.text('Nothing matches that.'));
  });

  testWidgets('a host without a Git project says it has no trackers to read', (
    tester,
  ) async {
    await pumpPage(tester, repository: false, gitProjects: const []);
    expectOne(find.text('No trackers to read'));
    expectOne(
      find.text('Add a project whose remote is on a supported tracker.'),
    );
    expectNone(find.text('No issues under these filters.'));
  });

  testWidgets('a failed read of the host’s Git projects says the issues could '
      'not be listed, not that no trackers are set up', (tester) async {
    await pumpPage(
      tester,
      repository: false,
      gitProjectsError: StateError('offline'),
    );
    expectOne(find.text('Could not list issues.'));
    expectNone(find.text('No trackers to read'));
  });

  testWidgets('a host that goes offline is named with its problem once the '
      'list reads again', (tester) async {
    await pumpPage(tester, repository: false, gitProjects: const []);
    state.failHost(null, _problem);
    await tester.enterText(find.byKey(const Key('issues search')), 'crash');
    await tester.pumpAndSettle();
    expectOne(find.text("Can’t reach This Mac"));
    expectOne(find.text(_problem));
    expectNone(find.text('No trackers to read'));
  });

  testWidgets('an issue shows its activity, linked pull requests and older '
      'comments, takes a comment and a new state, and is edited in place', (
    tester,
  ) async {
    final git = await openCrash(
      tester,
      detail: detailOf(cursor: 'older'),
      labels: const ['perf'],
      older: olderComments,
    );
    expectOne(find.text('It crashes when the app starts.'));
    expectOne(find.text('Activity (2)'));
    expectOne(find.text('Same here.'));
    expectOne(find.textContaining('added the bug label'));
    expectOne(find.text('Linked pull requests'));
    expectOne(find.text('Closes this issue'));
    await tap(tester, find.text('Load older comments'));
    expect(git.calls.last, 'issue 7 older older');
    expectOne(find.text('First report.'));

    await typeInto(tester, find.byKey(const Key('issue comment')), 'On it.');
    await tap(tester, find.text('Comment'));
    expect(git.calls, contains('issue 7 comment On it.'));

    await tap(tester, find.byKey(const Key('issue state')));
    await tap(tester, find.text('Closed').last);
    expect(git.calls, contains('issue 7 state Closed'));

    await tap(tester, find.byTooltip('Edit title'));
    await tester.enterText(
      find.byKey(const Key('Issue title')),
      'Crash at start',
    );
    await tap(tester, find.text('Save'));
    expect(git.calls, contains('issue 7 update title=Crash at start'));

    await pick(tester, 'issue labels', ['perf']);
    expect(
      git.calls,
      contains('issue 7 update labels=good\u200dfirst,perf'),
      reason: 'labels go back to the tracker raw, not as shown',
    );
  });

  testWidgets('a saved view keeps the filters on this device and brings them '
      'back', (tester) async {
    final git = await pumpPage(tester);
    await pick(tester, 'issue filters', ['Involvement', 'Assigned to me']);
    await pick(tester, 'issue views', ['Save current view…']);
    expectOne(find.text('Save issue view'));
    await tester.enterText(find.byKey(const Key('issue view name')), 'Mine');
    await tap(tester, find.text('Save'));
    expect(issueViews.value.single.name, 'Mine');
    await pick(tester, 'issue filters', ['Involvement', 'Everyone']);
    expect(git.calls.last, 'issues open all');
    await pick(tester, 'issue views', ['Mine']);
    expect(git.calls.last, 'issues open assigned');
  });

  BridgeIssueListing pagedOf(
    List<BridgeIssueSummary> issues, {
    Map<String, String> next = const {},
  }) => BridgeIssueListing(
    issues: issues,
    problems: const [],
    projects: listingOf(const []).projects,
    scopes: const [],
    trackers: const [
      BridgeIssueTracker(
        tracker: 'github',
        host: 'github.com',
        projects: 1,
        configured: true,
      ),
      BridgeIssueTracker(
        tracker: 'gitlab',
        host: 'gitlab.com',
        projects: 2,
        configured: true,
      ),
      BridgeIssueTracker(
        tracker: 'linear',
        host: 'linear.app',
        projects: 0,
        configured: false,
        detail: 'Linear is not signed in.',
      ),
    ],
    nextCursors: [
      for (final MapEntry(:key, :value) in next.entries)
        BridgeIssueCursor(key: key, cursor: value),
    ],
  );

  final first = issueOf(number: 7, title: 'Crash on start', host: 'github.com');
  final lost = issueOf(number: 9, title: 'Lost draft', host: 'github.com');

  testWidgets('the list comes back with the filters last used, loads more '
      'per tracker past its first page, and a refresh reads that deep '
      'again', (tester) async {
    Map<String, Object?>? saved;
    issueViews
      ..remembered = const IssueFilters(state: 'closed')
      ..saveTo = (json) async => saved = json;
    addTearDown(() => issueViews.saveTo = null);
    final git = await pumpPage(
      tester,
      listing: pagedOf(
        [first, issueOf(number: 8, title: 'Slow merge', host: 'gitlab.com')],
        next: {'github.com project-1': 'g2'},
      ),
    );
    git.issuePages['g2'] = pagedOf([lost]);
    expect(git.calls.first, 'issues closed all');
    expectOne(find.text('GitHub · github.com · 1 project'));
    expectOne(find.text('GitLab · gitlab.com · 2 projects'));
    git.failures['issuesMore'] = StateError('rate limited');
    await tap(tester, find.text('Load more'));
    expectOne(find.textContaining('rate limited'));
    git.failures.remove('issuesMore');
    await tap(tester, find.text('Retry'));
    expect(git.calls.last, 'issues closed all cursors=g2');
    expectOne(find.text('Lost draft'));
    expectNone(find.text('Load more'));
    git.calls.clear();
    await tap(tester, find.byTooltip('Refresh issues'));
    expect(git.calls, ['issues closed all', 'issues closed all cursors=g2']);
    expectOne(find.text('Lost draft'));

    await pick(tester, 'issue filters', ['State', 'Open']);
    expect(git.calls.last, 'issues open all');
    expect((saved?['filters'] as Map?)?['state'], 'open');
    expectNone(find.text('Lost draft'));
  });

  testWidgets('a page still loading when the filters change or a second '
      'refresh starts neither sticks on Loading nor loses the pages read', (
    tester,
  ) async {
    final git = await pumpPage(
      tester,
      listing: pagedOf([first], next: {'github.com project-1': 'g2'}),
    );
    git.issuePages['g2'] = pagedOf([lost]);
    final slow = Completer<void>();
    git.gates['issuesMore'] = slow;
    await tap(tester, find.text('Load more'));
    expectOne(find.text('Loading…'));
    await pick(tester, 'issue filters', ['State', 'Closed']);
    slow.complete();
    await tester.pumpAndSettle();
    git.gates.remove('issuesMore');
    expectNone(find.text('Loading…'));
    await tap(tester, find.text('Load more'));
    expect(git.calls.last, 'issues closed all cursors=g2');
    expectOne(find.text('Lost draft'));

    final refreshing = Completer<void>();
    git.gates['issuesMore'] = refreshing;
    await tap(tester, find.byTooltip('Refresh issues'));
    await tap(tester, find.byTooltip('Refresh issues'));
    git.gates.remove('issuesMore');
    refreshing.complete();
    await tester.pumpAndSettle();
    expectOne(find.text('Lost draft'));
  });

  test('saved views from before the name rules stay, and only a repeated or '
      'empty name is dropped', () {
    final long = 'L' * 90;
    issueViews.restore({
      'views': [
        for (final name in [long, 'Mine', 'mine', 'Mine', ' '])
          {'name': name, 'filters': const <String, Object?>{}},
      ],
    });
    expect(
      [for (final view in issueViews.value) view.name],
      [long, 'Mine', 'mine'],
    );
  });

  testWidgets('the tracker filter lists each tracker host, keeps one that is '
      'not set up out of reach, and asks T3 for that host alone', (
    tester,
  ) async {
    final git = await pumpPage(tester, listing: pagedOf([first]));
    await tap(tester, find.byKey(const Key('issue trackers')));
    expectOne(find.text('GitHub (github.com)'));
    await tap(tester, find.text('Linear (linear.app)'));
    expect(git.calls.last, 'issues open all');
    await tap(tester, find.text('GitLab (gitlab.com)'));
    expect(git.calls.last, 'issues open all host=gitlab.com');
    expect(issueViews.remembered.host, 'gitlab.com');
    expectOne(find.text('GitLab (gitlab.com)'));
  });

  testWidgets('a saved view shows when the filters drift from it, takes the '
      'new filters on Update, and is renamed under T3\'s name rules', (
    tester,
  ) async {
    issueViews.value = [
      (name: 'Team', filters: const IssueFilters(state: 'all')),
    ];
    await pumpPage(tester);
    await pick(tester, 'issue filters', ['Involvement', 'Assigned to me']);
    await pick(tester, 'issue views', ['Save current view…']);
    expect(
      tester
          .widget<TextField>(find.byKey(const Key('issue view name')))
          .controller!
          .text,
      'Issues Assigned to Me',
    );
    await tester.enterText(find.byKey(const Key('issue view name')), 'team ');
    await tap(tester, find.text('Save'));
    expectOne(find.text('A view with this name already exists.'));
    await tester.enterText(find.byKey(const Key('issue view name')), 'Mine');
    await tap(tester, find.text('Save'));
    await pick(tester, 'issue filters', ['State', 'Closed']);
    expectOne(find.text('Mine *'));
    await pick(tester, 'issue views', ['Update saved view']);
    expect(issueViews.value.last.filters.state, 'closed');
    expectOne(find.text('Mine'));
    await pick(tester, 'issue views', ['Rename view…']);
    await tester.enterText(find.byKey(const Key('issue view name')), '');
    await tap(tester, find.text('Save'));
    expectOne(find.text('Enter a name for this view.'));
    await tester.enterText(
      find.byKey(const Key('issue view name')),
      'Assigned',
    );
    await tap(tester, find.text('Save'));
    expect(
      [for (final view in issueViews.value) view.name],
      ['Team', 'Assigned'],
    );
    expectOne(find.text('Assigned'));
  });

  testWidgets('reactions on an issue and its comments change at once, name '
      'who reacted, and go back when the tracker refuses', (tester) async {
    final git = await openCrash(
      tester,
      detail: detailOf(
        react: true,
        reactions: const [
          BridgeReaction(
            content: 'heart',
            count: 4,
            actors: ['ana', 'bo', 'cy'],
            mine: true,
          ),
        ],
        commentReactions: const [
          BridgeReaction(
            content: 'eyes',
            count: 1,
            actors: ['dee'],
            mine: true,
          ),
        ],
      ),
    );
    expectOne(
      find.byTooltip('You, ana, bo, and 1 other reacted with heart emoji'),
    );
    await tap(tester, find.bySemanticsLabel('heart, 4'));
    expect(git.calls, contains('issue 7 unreact heart'));
    expectOne(find.bySemanticsLabel('heart, 3'));
    await tap(tester, find.bySemanticsLabel('eyes, 1'));
    expect(git.calls, contains('issue 7 unreact eyes on c1'));
    expectNone(find.bySemanticsLabel('eyes, 1'));

    git.failures['reactToIssue'] = StateError('no token');
    await tap(tester, find.byTooltip('Add a reaction').first);
    await tap(tester, find.bySemanticsLabel('rocket'));
    expect(git.calls, contains('issue 7 react rocket'));
    expectNone(find.bySemanticsLabel('rocket, 1'));
    expect(
      state.notices.value.map((notice) => notice.text),
      contains(startsWith('The reaction could not be saved.')),
    );
  });

  testWidgets('a comment says when it is internal, and offers no reaction '
      'where the tracker takes none', (tester) async {
    await openCrash(
      tester,
      detail: detailOf(
        comments: const [
          BridgeIssueComment(
            id: 'c1',
            author: 'bo',
            body: 'Same here.',
            at: '2026-11-15T10:00:00.000Z',
            internal: true,
            reactions: [],
          ),
        ],
      ),
    );
    expectOne(find.text('Internal note'));
    expectNone(find.byTooltip('Add a reaction'));
  });

  testWidgets('a comment goes as an internal note or a reply to the customer '
      'where the tracker has both, and its draft waits while the issue is '
      'closed', (tester) async {
    final git = await openCrash(tester, detail: detailOf(audiences: true));
    await typeInto(tester, find.byKey(const Key('issue comment')), 'Fixed.');
    await pick(tester, 'issue comment audience', ['Reply to customer']);
    await tap(tester, find.byTooltip('Back to the list'));
    await tap(tester, find.text('Crash on start'));
    expect(
      tester
          .widget<TextField>(find.byKey(const Key('issue comment')))
          .controller!
          .text,
      'Fixed.',
    );
    expectOne(find.text('Reply to customer'));
    await tap(tester, find.text('Comment'));
    expect(git.calls, contains('issue 7 comment Fixed. to public'));
    expectOne(find.text('Internal note'));
    await tap(tester, find.byTooltip('Back to the list'));
    await tap(tester, find.text('Crash on start'));
    expect(
      tester
          .widget<TextField>(find.byKey(const Key('issue comment')))
          .controller!
          .text,
      isEmpty,
    );
  });

  testWidgets('an issue opened beside a thread links to it and back, and '
      'names the threads linking it', (tester) async {
    final git = FakeGit(status: gitStatusOf(provider: null))
      ..issueListing = listingOf([crash])
      ..issueDetail = detailOf();
    final host = FakeAgentHost(
      session: FakeSession()..gitBackend = git,
      git: git,
    )..threadList = [threadOf('thread-1')];
    final state = SessionState(host);
    addTearDown(state.dispose);
    await state.loadStart();
    await state.openThread('thread-1', root: acmeRoot);
    await pumpApp(
      tester,
      Scaffold(
        body: IssuesPage(state: state, onClose: () {}),
      ),
      size: const Size(1000, 1200),
    );
    await tap(tester, find.text('Crash on start'));
    expectNone(find.byKey(const Key('issue linked threads')));
    git.issueThreadList = [
      const BridgeIssueThread(
        id: 'thread-1',
        projectId: 'project-1',
        title: 'Fix the crash',
        archived: false,
        settled: false,
      ),
    ];
    await tap(tester, find.byTooltip('Link to this thread'));
    expect(host.calls, contains('link thread-1 7 #7 Crash on start'));
    expectOne(find.byTooltip('Unlink from this thread'));
    await tap(tester, find.byKey(const Key('issue linked threads')));
    expectOne(find.text('Fix the crash'));
    await tester.tapAt(.zero);
    await tester.pumpAndSettle();
    git.issueThreadList = [];
    await tap(tester, find.byTooltip('Unlink from this thread'));
    expect(host.calls, contains('unlink thread-1 7'));
    expectOne(find.byTooltip('Link to this thread'));
  });

  testWidgets('an issue links to and opens threads of its own host only, also '
      'beside a thread with the same id on another host', (tester) async {
    FakeAgentHost hostOf(String environment, String title) {
      final git = FakeGit()
        ..issueListing = listingOf([crash])
        ..issueDetail = detailOf()
        ..issueThreadList = [
          for (final id in ['thread-1', 'thread-2'])
            BridgeIssueThread(
              id: id,
              projectId: 'project-1',
              title: 'Linked $id',
              archived: false,
              settled: false,
            ),
        ];
      return FakeAgentHost(git: git)
        ..environment = environment
        ..gitProjectList = [acmeGitLabProject]
        ..threadList = [
          threadOf('thread-1', title: title),
          threadOf('thread-3', title: 'Other $title'),
        ];
    }

    final here = hostOf('env-here', 'Local work');
    final there = hostOf('env-there', 'Remote work');
    final state = SessionState(here);
    addTearDown(state.dispose);
    await state.addHost('remote', there);
    await state.openThread('thread-1', root: acmeRoot);
    await pumpApp(
      tester,
      Scaffold(
        body: IssuesPage(state: state, onClose: () {}),
      ),
      size: const Size(1000, 1200),
    );
    await tap(tester, find.text('Crash on start'));
    expectOne(find.byTooltip('Unlink from this thread'));

    await state.openThread('thread-1', address: 'remote', root: acmeRoot);
    await tester.pumpAndSettle();
    expectNone(find.byTooltip('Unlink from this thread'));
    await tap(tester, find.byTooltip('Link to thread'));
    expectNone(find.text('Other Remote work'));
    await tap(tester, find.text('Other Local work'));
    expect(here.calls, contains('link thread-3 7 #7 Crash on start'));
    expect(there.calls, isNot(contains(startsWith('link '))));

    here.threadList = [...here.threadList, threadOf('thread-2')];
    for (final id in ['thread-1', 'thread-2']) {
      await state.openThread('thread-3', address: 'remote', root: acmeRoot);
      await tester.pumpAndSettle();
      await tap(tester, find.byKey(const Key('issue linked threads')));
      await tap(tester, find.text('Linked $id'));
      expect(state.thread.key, (environment: 'env-here', thread: id));
      expect(state.thread.session, isNotNull);
    }
  });

  testWidgets('without a thread open, an issue is linked to one chosen from '
      'the active threads of its host', (tester) async {
    final git = await pumpPage(tester, listing: listingOf([crash]));
    git
      ..issueDetail = detailOf()
      ..issueThreadList = [
        const BridgeIssueThread(
          id: 'thread-2',
          projectId: 'project-1',
          title: 'Older try',
          archived: false,
          settled: true,
        ),
      ];
    state.recent.value = [
      HostThread(
        host: state.hostOf(null)!,
        address: null,
        environment: state.environmentOf(null)!,
        root: acmeRoot,
        thread: threadOf('thread-1', title: 'Fix login'),
      ),
      HostThread(
        host: state.hostOf(null)!,
        address: null,
        environment: state.environmentOf(null)!,
        root: acmeRoot,
        thread: threadOf('thread-2', title: 'Older try'),
      ),
    ];
    await tap(tester, find.text('Crash on start'));
    await tap(tester, find.byTooltip('Link to thread'));
    expectOne(find.text('Link issue to a thread'));
    expectOne(find.text('Linked'));
    await tester.enterText(
      find.byKey(const Key('issue thread search')),
      'nothing',
    );
    await tester.pumpAndSettle();
    expectOne(find.textContaining('No matching active threads on'));
    final host = state.hostOf(null)! as FakeAgentHost;
    await confirmComposed(
      tester,
      find.byKey(const Key('issue thread search')),
      'fix',
    );
    expect(host.calls.where((call) => call.startsWith('link ')), isEmpty);
    await key(tester, .arrowDown);
    await key(tester, .enter);
    expect(host.calls, contains('link thread-1 7 #7 Crash on start'));
  });

  testWidgets('a label picker whose choices cannot be read says so and asks '
      'again when opened', (tester) async {
    final git = await pumpPage(tester, listing: listingOf([crash]));
    git
      ..issueDetail = detailOf()
      ..failures['issueCandidates'] = StateError('no token');
    await tap(tester, find.text('Crash on start'));
    await tap(tester, find.byKey(const Key('issue labels')));
    expectOne(find.text('The labels could not be read'));
    await tester.tapAt(.zero);
    await tester.pumpAndSettle();
    await tap(tester, find.byKey(const Key('issue labels')));
    expect(git.calls.where((call) => call.startsWith('candidates')).length, 2);
  });

  testWidgets('an edit saved while a comment is posting still reaches the '
      'tracker', (tester) async {
    final git = await openCrash(tester);
    final posting = Completer<void>();
    git.gates['commentOnIssue'] = posting;
    await typeInto(tester, find.byKey(const Key('issue comment')), 'On it.');
    await tester.tap(find.text('Comment'));
    await tester.pump();
    await tap(tester, find.byTooltip('Edit title'));
    await tester.enterText(find.byKey(const Key('Issue title')), 'Crash');
    await tester.tap(find.text('Save'));
    await tester.pump();
    posting.complete();
    await tester.pumpAndSettle();
    expect(git.calls, contains('issue 7 comment On it.'));
    expect(git.calls, contains('issue 7 update title=Crash'));
  });

  testWidgets('filter choices merge the trackers that answer and skip one '
      'that fails', (tester) async {
    final listing = listingOf([crash]);
    final git = await pumpPage(
      tester,
      listing: BridgeIssueListing(
        issues: listing.issues,
        problems: const [],
        projects: listing.projects,
        scopes: [
          ...listing.scopes,
          const BridgeIssueScope(
            projectId: 'project-2',
            tracker: 'github',
            host: 'github.com',
            scope: 'owner/web',
          ),
        ],
        trackers: const [],
        nextCursors: const [],
      ),
    );
    git
      ..issueChoices = labelChoices(['perf'])
      ..failures['issueCandidates'] = StateError('no token');
    await tap(tester, find.byKey(const Key('issue filters')));
    await tap(tester, find.text('Labels'));
    expectOne(find.text('perf'));
  });

  testWidgets('quick label picks build on each other, and a second press '
      'does not post a comment twice', (tester) async {
    final git = await pumpPage(tester, listing: listingOf([crash]));
    git
      ..issueDetail = detailOf()
      ..issueChoices = labelChoices(['perf', 'docs']);
    final updating = Completer<void>();
    git.gates['updateIssue'] = updating;
    await tap(tester, find.text('Crash on start'));
    await pick(tester, 'issue labels', ['perf']);
    await pick(tester, 'issue labels', ['docs']);
    updating.complete();
    await tester.pumpAndSettle();
    expect(
      git.calls.where((call) => call.contains('update labels=')).last,
      'issue 7 update labels=good\u200dfirst,perf,docs',
    );

    final posting = Completer<void>();
    git.gates['commentOnIssue'] = posting;
    await typeInto(tester, find.byKey(const Key('issue comment')), 'On it.');
    await tester.tap(find.text('Comment'));
    await tester.pump();
    await tester.tap(find.textContaining('omment').last);
    await tester.pump();
    posting.complete();
    await tester.pumpAndSettle();
    expect(git.calls.where((call) => call.contains(' comment ')).length, 1);
  });

  testWidgets('a label edit the tracker refuses reads the issue again, so the '
      'picker shows what the tracker holds', (tester) async {
    final git = await openCrash(tester, labels: const ['perf']);
    git.failures['updateIssue'] = StateError('refused');
    await pick(tester, 'issue labels', ['perf']);
    expectOne(find.text('good<U+200D>first'));
    expect(git.calls.where((call) => call == 'issue 7').length, 2);
  });

  testWidgets('a refresh of an issue that finishes after another one opened '
      'leaves the open issue on screen', (tester) async {
    final git = await pumpPage(
      tester,
      listing: listingOf([crash, issueOf(number: 9, title: 'Slow search')]),
    );
    git
      ..issueDetail = detailOf()
      ..issueDetails['9'] = detailOf(
        summary: issueOf(number: 9, title: 'Slow search'),
        body: 'Search takes seconds.',
        comments: const [],
      );
    await tap(tester, find.text('Crash on start'));
    final late = Completer<void>();
    git.gates['issue'] = late;
    await tester.tap(find.byTooltip('Refresh issue'));
    await tester.pump();
    await tap(tester, find.byTooltip('Back to the list'));
    await tap(tester, find.text('Slow search'));
    late.complete();
    await tester.pumpAndSettle();
    expectOne(find.text('Search takes seconds.'));
    expectNone(find.text('It crashes when the app starts.'));
  });

  testWidgets('a slow, older listing does not replace the projects of the '
      'newer one', (tester) async {
    final git = await pumpPage(tester);
    final slow = Completer<void>();
    git.gates['issues'] = slow;
    await pick(tester, 'issue filters', ['State', 'Closed']);
    final newer = listingOf(const []);
    git.issueListing = BridgeIssueListing(
      issues: const [],
      problems: const [],
      projects: [
        ...newer.projects,
        const BridgeIssueProject(id: 'project-3', title: 'mobile'),
      ],
      scopes: newer.scopes,
      trackers: const [],
      nextCursors: const [],
    );
    await pick(tester, 'issue filters', ['State', 'All']);
    slow.complete();
    await tester.pumpAndSettle();
    await tap(tester, find.byKey(const Key('issue projects')));
    expectOne(find.text('mobile'));
  });

  testWidgets('the Projects menu names the projects once the first listing '
      'arrives', (tester) async {
    final first = Completer<void>();
    await pumpPage(tester, gate: first);
    first.complete();
    await tester.pumpAndSettle();
    await tap(tester, find.byKey(const Key('issue projects')));
    expectOne(find.text('acme-api'));
    expectOne(find.text('web'));
  });

  testWidgets('a label picked while earlier picks are still being saved keeps '
      'them, whatever the tracker answers in between', (tester) async {
    final git = await pumpPage(tester, listing: listingOf([crash]));
    git
      ..issueDetail = detailOf()
      ..issueChoices = labelChoices(['perf', 'docs', 'ci']);
    Future<void> label(String name) async {
      await tap(tester, find.byKey(const Key('issue labels')));
      await tap(tester, find.text(name).last);
    }

    final first = git.gates['updateIssue'] = Completer<void>();
    await tap(tester, find.text('Crash on start'));
    await label('perf');
    await label('docs');
    final second = git.gates['updateIssue'] = Completer<void>();
    git.issueDetail = detailOf(added: ['perf']);
    first.complete();
    await tester.pumpAndSettle();
    await label('ci');
    second.complete();
    await tester.pumpAndSettle();
    expect(
      git.calls.where((call) => call.contains('update labels=')).last,
      'issue 7 update labels=good\u200dfirst,perf,docs,ci',
    );
  });

  testWidgets('an older refresh of the issue does not replace a newer one', (
    tester,
  ) async {
    final git = await openCrash(tester);
    final late = git.gates['issue'] = Completer<void>();
    await tap(tester, find.byTooltip('Refresh issue'));
    git.issueDetail = detailOf(body: 'It no longer crashes.');
    await tap(tester, find.byTooltip('Refresh issue'));
    expectOne(find.text('It no longer crashes.'));
    late.complete();
    await tester.pumpAndSettle();
    expectOne(find.text('It no longer crashes.'));
  });

  testWidgets('a title or description the tracker refuses stays in its '
      'editor', (tester) async {
    final git = await openCrash(tester);
    await tap(tester, find.byTooltip('Edit title'));
    await tester.enterText(find.byKey(const Key('Issue title')), 'New title');
    git.failures['updateIssue'] = StateError('offline');
    await tap(tester, find.text('Save'));
    expectOne(find.text('New title'));
    await tap(tester, find.text('Cancel'));
    await tap(tester, find.text('Edit description'));
    await tester.enterText(
      find.byKey(const Key('Issue description')),
      'New words.',
    );
    git.failures['updateIssue'] = StateError('offline');
    await tap(tester, find.text('Save'));
    expectOne(find.text('New words.'));
  });

  testWidgets('⏎ saves a title, ⌘⏎ a description, and esc leaves both as '
      'they were', (tester) async {
    final git = await openCrash(tester);
    final title = find.byKey(const Key('Issue title'));
    final body = find.byKey(const Key('Issue description'));
    await tap(tester, find.byTooltip('Edit title'));
    await tester.enterText(title, 'Not this');
    await key(tester, .escape);
    expectNone(title);
    await tap(tester, find.byTooltip('Edit title'));
    await tester.enterText(title, 'New title');
    final saving = git.gates['updateIssue'] = Completer<void>();
    await tester.testTextInput.receiveAction(.done);
    await tester.pumpAndSettle();
    expectOne(find.text('Saving...'));
    saving.complete();
    await tester.pumpAndSettle();
    await tap(tester, find.text('Edit description'));
    await tester.enterText(body, 'New words.');
    await chord(tester, .metaLeft, .enter);
    expectNone(body);
    expect(git.calls.where((call) => call.contains(' update ')), [
      'issue 7 update title=New title',
      'issue 7 update body=New words.',
    ]);
  });

  testWidgets('a refused description is named in the notice when the issue '
      'is closed by then', (tester) async {
    final git = await openCrash(tester);
    await tap(tester, find.text('Edit description'));
    await tester.enterText(
      find.byKey(const Key('Issue description')),
      'New words.',
    );
    final saving = git.gates['updateIssue'] = Completer<void>();
    git.failures['updateIssue'] = StateError('offline');
    await tap(tester, find.text('Save'));
    await tap(tester, find.byTooltip('Back to the list'));
    saving.complete();
    await tester.pumpAndSettle();
    expect(
      state.notices.value.map((notice) => notice.text),
      contains(contains('New words.')),
    );
  });

  testWidgets('a refused comment comes back before what was typed since, and '
      'is named in the notice once the issue is closed', (tester) async {
    final git = await openCrash(tester);
    final comment = find.byKey(const Key('issue comment'));
    Future<Completer<void>> post(String text) async {
      final posting = git.gates['commentOnIssue'] = Completer<void>();
      git.failures['commentOnIssue'] = StateError('offline');
      await typeInto(tester, comment, text);
      await tester.tap(find.text('Comment'));
      await tester.pump();
      return posting;
    }

    final first = await post('On it.');
    await typeInto(tester, comment, 'One more thing');
    first.complete();
    await tester.pumpAndSettle();
    expectOne(find.text('On it.\n\nOne more thing'));

    final second = await post('Fixed in the next release.');
    await tap(tester, find.byTooltip('Back to the list'));
    second.complete();
    await tester.pumpAndSettle();
    expect(tester.takeException(), isNull);
    expect(
      state.notices.value.map((notice) => notice.text),
      contains(contains('Fixed in the next release.')),
    );
  });

  testWidgets('a refused comment stays with its issue: it never lands in '
      'another issue and comes back when its issue opens again', (
    tester,
  ) async {
    final slow = issueOf(number: 8, title: 'Slow search');
    final git = await pumpPage(tester, listing: listingOf([crash, slow]));
    git
      ..issueDetail = detailOf()
      ..issueDetails[slow.reference.key] = detailOf(summary: slow);
    await tap(tester, find.text('Crash on start'));
    final posting = git.gates['commentOnIssue'] = Completer<void>();
    git.failures['commentOnIssue'] = StateError('offline');
    await typeInto(tester, find.byKey(const Key('issue comment')), 'On it.');
    await tester.tap(find.text('Comment'));
    await tester.pump();
    await tap(tester, find.byTooltip('Back to the list'));
    await tap(tester, find.text('Slow search'));
    posting.complete();
    await tester.pumpAndSettle();
    expectNone(find.text('On it.'));
    await tap(tester, find.byTooltip('Back to the list'));
    await tap(tester, find.text('Crash on start'));
    expectOne(find.text('On it.'));
  });

  testWidgets('the list is read again after an issue changed', (tester) async {
    final git = await openCrash(tester);
    await tap(tester, find.byKey(const Key('issue state')));
    await tap(tester, find.text('Closed').last);
    git.issueListing = listingOf(const []);
    await tap(tester, find.byTooltip('Back to the list'));
    expectNone(find.text('Crash on start'));
  });

  testWidgets('older comments stay after a comment is posted, and Load older '
      'comments works while a write runs', (tester) async {
    final git = await openCrash(
      tester,
      detail: detailOf(cursor: 'older'),
      older: olderComments,
    );
    final posting = Completer<void>();
    git.gates['commentOnIssue'] = posting;
    await typeInto(tester, find.byKey(const Key('issue comment')), 'On it.');
    await tester.tap(find.text('Comment'));
    await tester.pump();
    await tap(tester, find.text('Load older comments'));
    expect(git.calls, contains('issue 7 older older'));
    posting.complete();
    await tester.pumpAndSettle();
    expectOne(find.text('First report.'));
  });

  testWidgets('a comment pushed off the first page stays in Activity after '
      'a refresh, and picking a view cancels a pending search', (tester) async {
    final git = await pumpPage(tester, listing: listingOf([crash]));
    BridgeIssueComment comment(String id, String body) => BridgeIssueComment(
      id: id,
      author: 'bo',
      body: body,
      at: '2026-11-15T1$id:00:00.000Z',
      internal: false,
      reactions: const [],
    );
    final first = detailOf(cursor: 'older');
    git
      ..issueDetail = first
      ..issuePage = BridgeIssueCommentPage(comments: [comment('0', 'Zero.')]);
    await tap(tester, find.text('Crash on start'));
    await tap(tester, find.text('Load older comments'));
    git.issueDetail = detailOf(
      cursor: 'newer-cursor',
      comments: [comment('2', 'On it.')],
    );
    await typeInto(tester, find.byKey(const Key('issue comment')), 'On it.');
    await tap(tester, find.text('Comment'));
    expectOne(find.text('Zero.'));
    expectOne(find.text('Same here.'));
    expectOne(find.text('On it.'));

    await tap(tester, find.byTooltip('Back to the list'));
    issueViews.value = const [
      (name: 'Closed ones', filters: IssueFilters(state: 'closed')),
    ];
    await tester.enterText(find.byKey(const Key('issues search')), 'crash');
    await pick(tester, 'issue views', ['Closed ones']);
    await tester.pump(const Duration(milliseconds: 400));
    await tester.pumpAndSettle();
    expect(git.calls.last, 'issues closed all');
  });
}
