import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/pull_request_tab.dart';
import 'package:liquid/src/agent/pull_requests_page.dart';
import 'package:liquid/src/rust/api/git.dart';
import 'package:liquid/src/rust/api/handoff.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/workspace/markdown_view.dart';

import 'fake_backend.dart';
import 'focus_kit.dart';

BridgePullRequestSummary summaryOf({
  required int number,
  required String title,
  String state = 'open',
  String? project,
}) => BridgePullRequestSummary(
  number: number,
  title: title,
  url: 'https://github.com/o/r/pull/$number',
  state: state,
  draft: false,
  base: 'main',
  head: 'branch-$number',
  author: 'octo',
  updated: '2026-11-16T10:00:00.000Z',
  checksState: 'passing',
  reviewDecision: 'approved',
  project: project,
);

const _problem =
    'Meta-Harness speaks API version 1; this client needs 2. Restart Meta-Harness, or update whichever side is older.';
const siteRoot = '/work/site';
const siteGitProject = BridgeHostProject(
  root: siteRoot,
  title: 'site',
  remoteUrl: 'git@gitlab.com:acme/site.git',
);

void main() {
  setUp(() {
    ChatMarkdown.read = (text) => plainMarkdown(text, true);
  });

  late SessionState state;

  Future<void> show(WidgetTester tester) => pumpApp(
    tester,
    Scaffold(
      body: PullRequestsPage(state: state, onClose: () {}),
    ),
  );

  Future<FakeGit> pumpPage(
    WidgetTester tester, {
    List<BridgePullRequestSummary> listed = const [],
    List<String> problems = const [],
    bool repository = true,
    String? provider,
    List<BridgeHostProject> gitProjects = const [acmeGitLabProject],
    Map<String, FakeGit> projectGits = const {},
  }) async {
    final git =
        FakeGit(
            status: gitStatusOf(repository: repository, provider: provider),
          )
          ..listed = [...listed]
          ..listProblems = [...problems];
    final host = FakeAgentHost(git: git)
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
      await tap(tester, find.text('Merged'));
      expect(git.calls.last, 'list merged all');
      await tap(tester, find.text('Authored'));
      expect(git.calls.last, 'list merged authored');
      await tap(tester, find.text('Failing'));
      expect(git.calls.last, 'list merged authored failing');
      await tap(tester, find.text('All').last);
      expect(git.calls.last, 'list merged authored');
      await tap(tester, find.text('Refactor the parser'));
      expectOne(find.byType(PullRequestView));
      expectOne(find.text('#9'));
      await tap(tester, find.byTooltip('Back to the list'));
      expectOne(find.text('Refactor the parser'));
    },
  );

  testWidgets('the page lists the open thread\'s project in a Git thread and '
      'every Git project of its agent host otherwise', (tester) async {
    final inGit = await pumpPage(tester);
    expect(inGit.pullRequestProjects, [<String>[]]);
    await tester.pumpWidget(const SizedBox.shrink());
    expect(inGit.closed, isFalse, reason: 'the thread keeps its checkout');

    final outside = await pumpPage(
      tester,
      repository: false,
      gitProjects: const [acmeGitLabProject, siteGitProject],
    );
    expect(outside.pullRequestProjects, [
      [acmeRoot, siteRoot],
    ]);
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

  for (final githubThread in [false, true]) {
    testWidgets(
      'GitHub Sources stay out of project listings (GitHub thread: $githubThread)',
      (tester) async {
        final git = await pumpPage(
          tester,
          repository: githubThread,
          provider: githubThread ? 'github' : null,
          gitProjects: const [acmeGitProject, siteGitProject],
        );
        expect(git.pullRequestProjects, [
          [siteRoot],
        ]);
      },
    );
  }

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
  });

  testWidgets('the page asks for the Git status itself while the watched '
      'status has not arrived', (tester) async {
    final git = FakeGit(status: gitStatusOf(provider: null))
      ..gates['watch'] = Completer();
    state = SessionState(FakeAgentHost(git: git))..chooseStartRoot(acmeRoot);
    addTearDown(state.dispose);
    await show(tester);
    expect(git.pullRequestProjects, [<String>[]]);
    expectOne(find.text('No pull requests yet.'));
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
      listed: [summaryOf(number: 9, title: 'Site header', project: siteRoot)],
    );
    await tap(tester, find.text('Site header'));
    expectOne(find.text('Fix the site header'));
    await tester.enterText(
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
        checks: const [BridgePullRequestCheck(name: 'lint', status: 'failure')],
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

  testWidgets(
    'a search narrows the list by the words typed, and a project without '
    'pull requests says so',
    (tester) async {
      final git = await pumpPage(tester);
      expectOne(find.text('No pull requests yet.'));
      await tester.enterText(
        find.byKey(const Key('pull requests search')),
        'parser',
      );
      await tester.pumpAndSettle();
      expect(git.calls.last, 'list open all parser');
      expectOne(find.text('No results'));
    },
  );

  testWidgets('an action taken in a pull request opened from the page reads '
      'it again, so its menu follows its new state', (tester) async {
    final git = await pumpPage(
      tester,
      listed: [summaryOf(number: 7, title: 'Add a feature')],
    );
    git.detail = pullRequestDetailOf(actions: ['close', 'reopen']);
    await tap(tester, find.text('Add a feature'));
    await tap(tester, find.byKey(const Key('pull request menu')));
    await tap(tester, find.text('Close pull request'));
    git.detail = pullRequestDetailOf(
      state: 'closed',
      actions: ['close', 'reopen'],
    );
    await tap(tester, find.text('Confirm close?'));
    await tap(tester, find.byKey(const Key('pull request menu')));
    expectOne(find.text('Reopen pull request'));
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

  testWidgets('a late refresh of a pull request in one project does not '
      'replace the same number in another project', (tester) async {
    final acme = FakeGit(status: gitStatusOf(repository: false))
      ..listed = [
        summaryOf(number: 5, title: 'Acme five', project: acmeRoot),
        summaryOf(number: 5, title: 'Site five', project: siteRoot),
      ]
      ..detail = pullRequestDetailOf(number: 5, title: 'Acme detail');
    final site = FakeGit()
      ..detail = pullRequestDetailOf(number: 5, title: 'Site detail');
    final host = FakeAgentHost(git: acme)
      ..gitProjectList = [acmeGitLabProject, siteGitProject]
      ..projectGits[siteRoot] = site;
    state = SessionState(host)..chooseStartRoot(acmeRoot);
    addTearDown(state.dispose);
    await show(tester);
    await tap(tester, find.text('Acme five'));
    final late = acme.gates['pullRequest'] = Completer<void>();
    await tap(tester, find.byKey(const Key('pull request menu')));
    await tap(tester, find.text('Refresh'));
    await tap(tester, find.byTooltip('Back to the list'));
    await tap(tester, find.text('Site five'));
    late.complete();
    await tester.pumpAndSettle();
    expectOne(find.text('Site detail'));
    expectNone(find.text('Acme detail'));
  });

  testWidgets('a pull request whose project T3 no longer knows opens nothing '
      'and says why', (tester) async {
    await pumpPage(
      tester,
      repository: false,
      gitProjects: const [acmeGitLabProject, siteGitProject],
      listed: [summaryOf(number: 9, title: 'Orphan')],
    );
    await tap(tester, find.text('Orphan'));
    expectNone(find.byType(PullRequestView));
    expect(state.notice.value?.text, contains('#9'));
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
    await tester.enterText(find.byKey(const Key('pull requests search')), 'a');
    await tester.pumpAndSettle();
    expectOne(find.text("Can’t reach This Mac"));
    expectOne(find.text(_problem));
    expectNone(find.text('No Git projects in this workspace'));
  });

  testWidgets('after the host reconnects the page reads its pull requests '
      'through the new connection', (tester) async {
    await pumpPage(
      tester,
      repository: false,
      listed: [summaryOf(number: 1, title: 'Before')],
    );
    expectOne(find.text('Before'));
    final fresh = FakeGit(status: gitStatusOf(repository: false))
      ..listed = [summaryOf(number: 2, title: 'After')];
    await state.addHost(
      null,
      FakeAgentHost(git: fresh)..gitProjectList = const [acmeGitLabProject],
    );
    await tester.enterText(find.byKey(const Key('pull requests search')), 'a');
    await tester.pumpAndSettle();
    expectOne(find.text('After'));
  });

  testWidgets('a pull request listed for the open project opens after its '
      'agent host reconnected', (tester) async {
    final listed = [summaryOf(number: 1, title: 'Before')];
    await pumpPage(tester, listed: listed);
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

  testWidgets('a failed read of the host’s Git projects lists the projects it '
      'remembered', (tester) async {
    final git = FakeGit(status: gitStatusOf(repository: false));
    final host = FakeAgentHost(git: git)..gitProjectList = [acmeGitLabProject];
    state = SessionState(host)..chooseStartRoot(acmeRoot);
    addTearDown(state.dispose);
    await state.loadStart();
    host.gitProjectsError = StateError('offline');
    await show(tester);
    expect(git.pullRequestProjects, [
      [acmeRoot],
    ]);
    expectNone(find.text('Could not list pull requests.'));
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
