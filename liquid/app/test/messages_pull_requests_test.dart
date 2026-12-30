import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/pull_request_order.dart';
import 'package:liquid/src/agent/pull_request_tab.dart';
import 'package:liquid/src/rust/third_party/meta_harness_core.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/workspace/device_views.dart';
import 'package:liquid/src/workspace/markdown_view.dart';

import 'fake_backend.dart';
import 'focus_kit.dart';
import 'messages_kit.dart';

PullRequestSummary summaryOf({
  required int number,
  required String title,
  String state = 'open',
  String? project,
  String? checksState = 'passing',
  String? reviewDecision = 'approved',
  String? updated,
  String created = '',
  bool draft = false,
  bool reviewRequested = false,
  bool conflicting = false,
  bool authored = false,
  String repository = 'owner/repo',
}) => PullRequestSummary(
  labels: const [],
  number: number,
  title: title,
  url: 'https://github.com/o/r/pull/$number',
  state: state,
  draft: draft,
  base: 'main',
  head: 'branch-$number',
  author: 'octo',
  updated: updated ?? '2026-11-16T10:00:00.000Z',
  created: created,
  checksState: checksState,
  reviewDecision: reviewDecision,
  reviewRequested: reviewRequested,
  conflicting: conflicting,
  authored: authored,
  project: project,
  repository: repository,
);

const _problem =
    'Meta-Harness speaks API version 1; this client needs 2. Restart Meta-Harness, or update whichever side is older.';
const siteRoot = '/work/site';
const siteGitProject = HostProject(
  root: siteRoot,
  title: 'site',
  remoteUrl: 'git@gitlab.com:acme/site.git',
);

void main() {
  setUp(() {
    pullRequestViews.restore(null);
    ChatMarkdown.read = (text) => plainMarkdown(text, true);
  });

  late SessionState state;
  late FakeAgentHost host;

  Future<void> show(WidgetTester tester) =>
      mountMessagesList(tester, state, pullRequestViews);

  Future<FakeGit> pumpPage(
    WidgetTester tester, {
    List<PullRequestSummary> listed = const [],
    List<String> problems = const [],
    bool repository = true,
    String? provider,
    List<HostProject> gitProjects = const [acmeGitLabProject],
    Map<String, FakeGit> projectGits = const {},
  }) async {
    final git =
        FakeGit(
            status: gitStatusOf(repository: repository, provider: provider),
          )
          ..listed = [...listed]
          ..listProblems = [...problems]
          ..sizes[2] = const LineCount(added: 90, removed: 10)
          ..sizes[3] = const LineCount(added: 3, removed: 1);
    host = FakeAgentHost(git: git)
      ..gitProjectList = gitProjects
      ..projectGits.addAll(projectGits);
    state = SessionState(host)..chooseStartRoot(acmeRoot);
    addTearDown(state.dispose);
    await show(tester);
    return git;
  }

  testWidgets(
    'the Pull requests page lists the project’s open pull requests, filters '
    'them by state and involvement, and opens one in the detail view',
    (tester) async {
      final git = await pumpPage(
        tester,
        listed: [
          summaryOf(number: 7, title: 'Add a feature'),
          summaryOf(number: 9, title: 'Refactor the parser', state: 'merged'),
        ],
      );
      expect(git.calls, ['list open all']);
      expect(find.text('Add a feature'), findsOneWidget);
      await pickIn(tester, 'filter', ['State', 'Merged']);
      expect(git.calls.last, 'list merged all');
      await pickIn(tester, 'filter', ['Involvement', 'Authored']);
      expect(git.calls.last, 'list merged authored');
      await pickIn(tester, 'filter', ['Checks', 'Failing']);
      expect(git.calls.last, 'list merged authored failing');
      await tap(tester, find.text('Checks: Failing'));
      expect(git.calls.last, 'list merged authored');
      await tap(tester, find.text('Refactor the parser'));
      expectOne(find.byType(PullRequestView));
      expect(find.text('#9'), findsNWidgets(2));
      await tap(tester, find.byTooltip('Back to the list'));
      expectOne(find.text('Refactor the parser'));
      await typeInto(
        tester,
        find.byKey(const Key('repository search')),
        'parser',
      );
      expect(git.calls.last, 'list merged authored parser');
    },
  );

  test('newest and oldest go by the day a pull request was opened', () {
    final pulls = [
      summaryOf(number: 1, title: 'old', created: '2026-11-01T10:00:00.000Z'),
      summaryOf(number: 2, title: 'unknown'),
      summaryOf(number: 3, title: 'new', created: '2026-11-09T10:00:00.000Z'),
    ];
    List<int> by(PullRequestSort sort) => [
      for (final pull in [...pulls]..sort(pullRequestOrder(sort, (_) => null)))
        pull.number,
    ];
    expect(by(.newest), [3, 1, 2]);
    expect(by(.oldest), [1, 3, 2]);
    expect(by(.updated), [1, 2, 3]);
  });

  testWidgets('a listed pull request never opens on another agent host at its '
      'address', (tester) async {
    await pumpPage(
      tester,
      repository: false,
      projectGits: {
        acmeRoot: FakeGit()
          ..listed = [
            summaryOf(number: 7, title: 'Add a feature', project: acmeRoot),
          ],
      },
    );
    final there = FakeGit();
    final other = FakeAgentHost()
      ..environment = 'other-env'
      ..gitProjectList = const [acmeGitLabProject]
      ..projectGits[acmeRoot] = there;
    await state.addHost(null, other);
    await tester.pumpAndSettle();
    await tap(tester, find.text('Add a feature'));
    expectOne(find.text('Could not read this pull request.'));
  });

  testWidgets('a project on GitHub is listed without a Source, also beside '
      'other projects of its agent host', (tester) async {
    final inGit = await pumpPage(
      tester,
      provider: 'github',
      gitProjects: const [acmeGitProject],
    );
    expect(inGit.pullRequestProjects, [<String>[]]);
    expectOne(find.text('acme-api on GitHub · read through This Mac'));
    await tester.pumpWidget(const SizedBox.shrink());
    final outside = await pumpPage(
      tester,
      repository: false,
      gitProjects: const [acmeGitProject, siteGitProject],
    );
    expect(outside.pullRequestProjects, [
      [acmeRoot, siteRoot],
    ]);
    expectOne(find.text('2 projects · read through This Mac'));
  });

  testWidgets('opening the page reads the host\'s Git projects again, so a '
      'project added meanwhile is listed', (tester) async {
    final git = FakeGit(status: gitStatusOf(repository: false));
    final host = FakeAgentHost(git: git);
    state = SessionState(host)..chooseStartRoot(acmeRoot);
    addTearDown(state.dispose);
    await state.loadStart();
    host.gitProjectList = [acmeGitLabProject, siteGitProject];
    await show(tester);
    expect(git.pullRequestProjects, [
      [acmeRoot, siteRoot],
    ]);
    host.gitProjectsError = StateError('offline');
    await tester.pumpWidget(const SizedBox.shrink());
    await show(tester);
    expect(git.pullRequestProjects.skip(1), [
      [acmeRoot, siteRoot],
    ]);
  });

  testWidgets('the page asks for a Git status that has not arrived', (
    tester,
  ) async {
    final git = FakeGit(status: gitStatusOf(provider: null))
      ..gates['watch'] = Completer();
    state = SessionState(FakeAgentHost(git: git))..chooseStartRoot(acmeRoot);
    addTearDown(state.dispose);
    await show(tester);
    expect(git.pullRequestProjects, [<String>[]]);
  });

  testWidgets('a pull request of another Git project opens with that '
      'project while a thread outside Git is open', (tester) async {
    final site = FakeGit()
      ..detail = pullRequestDetailOf(number: 9, title: 'Fix the site header');
    final open = await pumpPage(
      tester,
      repository: false,
      gitProjects: const [acmeGitLabProject, siteGitProject],
      projectGits: {siteRoot: site},
      listed: [
        summaryOf(number: 9, title: 'Site header', project: siteRoot),
        summaryOf(number: 8, title: 'Orphan'),
      ],
    );
    await tap(tester, find.text('Orphan'));
    expectNone(find.byType(PullRequestView));
    expect(state.notice.value?.text, contains('#8'));
    await tap(tester, find.text('Site header'));
    expectOne(find.text('Fix the site header'));
    await typeInto(
      tester,
      find.byKey(const Key('pull request composer')),
      'Looks good',
    );
    await tap(tester, find.text('Send'));
    expect(site.calls, contains('pr 9 comment Looks good'));
    expect(open.calls, isNot(contains('pr 9 comment Looks good')));
    await tester.pumpWidget(const SizedBox.shrink());
    expect(site.closed, isTrue);
  });

  testWidgets('fixing the findings of another project\'s pull request from '
      'a project outside Git starts a draft in that project', (tester) async {
    final site = FakeGit()
      ..detail = pullRequestDetailOf(
        number: 9,
        checks: const [PullRequestCheck(name: 'lint', status: 'failure')],
      );
    await pumpPage(
      tester,
      repository: false,
      gitProjects: const [acmeGitLabProject, siteGitProject],
      projectGits: {siteRoot: site},
      listed: [summaryOf(number: 9, title: 'Site header', project: siteRoot)],
    );
    await tap(tester, find.text('Site header'));
    await tap(tester, find.byKey(const Key('pull request menu')));
    await tap(tester, find.text('Fix findings in a thread'));
    expect(site.calls, contains('pr worktree https://github.com/o/r/pull/9'));
    expect(state.thread.draft, isTrue);
    expect(state.thread.startRoot.value, siteRoot);
    expect(state.thread.worktree.value, '/worktrees/pr');
  });

  testWidgets('a refresh that ends late does not put one pull request under '
      'another one', (tester) async {
    final git = await pumpPage(
      tester,
      listed: [
        summaryOf(number: 7, title: 'Add a feature'),
        summaryOf(number: 9, title: 'Refactor the parser'),
      ],
    );
    await tap(tester, find.text('Add a feature'));
    final late = git.gates['pullRequest'] = Completer<void>();
    await tap(tester, find.byKey(const Key('pull request menu')));
    await tap(tester, find.text('Refresh'));
    await tap(tester, find.byTooltip('Back to the list'));
    git.detail = pullRequestDetailOf(number: 9, title: 'Refactor the parser');
    await tap(tester, find.text('Refactor the parser'));
    git.detail = pullRequestDetailOf(number: 7, title: 'Add a feature');
    late.complete();
    await tester.pumpAndSettle();
    expectOne(find.text('Refactor the parser'));
    expectNone(find.text('Add a feature'));
  });

  testWidgets('a refresh that fails keeps the pull request on screen', (
    tester,
  ) async {
    final git = await pumpPage(
      tester,
      listed: [summaryOf(number: 7, title: 'Add a feature')],
    );
    await tap(tester, find.text('Add a feature'));
    git.failures['pullRequest'] = StateError('offline');
    await tap(tester, find.byKey(const Key('pull request menu')));
    await tap(tester, find.text('Refresh'));
    expectOne(find.byType(PullRequestView));
    expectNone(find.text('Could not read this pull request.'));
  });

  testWidgets('the empty workspace explains missing Git projects and an offline '
      'host', (tester) async {
    await pumpPage(tester, repository: false, gitProjects: const []);
    expectOne(find.text('No Git projects in this workspace'));
    expectOne(
      find.text(
        'Add a project, and the pull requests from its repository appear here.',
      ),
    );
    expectNone(find.text('No pull requests yet.'));
    state.failHost(null, _problem);
    await tester.pumpAndSettle();
    expectOne(find.text("Can’t reach This Mac"));
    expectOne(find.text(_problem));
    expectNone(find.text('No Git projects in this workspace'));
  });

  testWidgets('a listed pull request opens after its agent host '
      'reconnected', (tester) async {
    await pumpPage(
      tester,
      listed: [
        summaryOf(number: 1, title: 'Before', draft: true, conflicting: true),
      ],
    );
    expectOne(find.text('Conflicts with main'));
    final fresh = FakeGit()
      ..detail = pullRequestDetailOf(number: 1, title: 'After');
    await state.addHost(null, FakeAgentHost(git: fresh));
    await tap(tester, find.text('Before'));
    expectOne(find.text('After'));
  });

  testWidgets('a failed read of the host’s Git projects keeps the host '
      'connected and the page readable', (tester) async {
    final git = FakeGit(status: gitStatusOf(repository: false));
    final host = FakeAgentHost(git: git)
      ..gitProjectsError = StateError('offline');
    state = SessionState(host)..chooseStartRoot(acmeRoot);
    addTearDown(state.dispose);
    await show(tester);
    expectNone(find.text("Can’t reach This Mac"));
    expectNone(find.text('No Git projects in this workspace'));
    expectOne(find.text('Could not list pull requests.'));
  });

  testWidgets('a read of several projects that fails keeps the rows and says '
      'so instead of an empty list', (tester) async {
    final git = await pumpPage(
      tester,
      repository: false,
      gitProjects: const [acmeGitLabProject, siteGitProject],
      listed: [summaryOf(number: 7, title: 'Kept', project: siteRoot)],
    );
    git
      ..listed = []
      ..listReason = .rateLimited;
    await tap(tester, find.byKey(const Key('refresh')));
    expectOne(find.text('Kept'));
    expectOne(find.textContaining('rate limit'));
  });

  for (final hasResults in [true, false]) {
    testWidgets('a listing error stays visible (other results: $hasResults)', (
      tester,
    ) async {
      const problem = 'Could not read the pull requests of site: No token.';
      await pumpPage(
        tester,
        listed: [if (hasResults) summaryOf(number: 7, title: 'Add a feature')],
        problems: const [problem],
      );
      expectOne(find.text(problem));
      expect(
        find.text('Add a feature'),
        hasResults ? findsOneWidget : findsNothing,
      );
      expect(
        find.text('No pull requests yet.'),
        hasResults ? findsNothing : findsOneWidget,
      );
    });
  }
}
