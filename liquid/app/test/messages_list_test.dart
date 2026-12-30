import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/git.dart';
import 'package:liquid/src/rust/api/handoff.dart';
import 'package:liquid/src/rust/api/source.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/workspace/device_views.dart';
import 'package:liquid/src/workspace/messages_place.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'fake_backend.dart';
import 'focus_kit.dart';
import 'messages_kit.dart';
import 'messages_pull_requests_test.dart' show summaryOf;
import 'repository_kit.dart';

const _wide = Size(1240, 900);

void main() {
  setUp(() => pullRequestViews.restore(null));
  tearDown(() => pullRequestViews.saveTo = null);

  (SessionState, FakeAgentHost, FakeGit) opened({
    BridgeHostProject project = acmeGitProject,
  }) {
    final git = FakeGit(status: gitStatusOf(provider: 'github'))
      ..listed = [summaryOf(number: 7, title: 'Add a feature')];
    final host = FakeAgentHost(git: git)..gitProjectList = [project];
    final state = SessionState(host)..chooseStartRoot(acmeRoot);
    addTearDown(state.dispose);
    return (state, host, git);
  }

  testWidgets('the list goes on past its first page, keeps the page that '
      'loaded when the next one fails, and says what is sorted', (
    tester,
  ) async {
    final (state, _, git) = opened();
    git
      ..listNext = [const BridgeListCursor(key: 'page', cursor: 'next')]
      ..listedNext = [summaryOf(number: 3, title: 'Older work')]
      ..failures['listMore'] = StateError('offline');
    await mountMessagesList(tester, state, pullRequestViews, size: _wide);
    expectOne(
      find.text('1 loaded. Merge readiness sorts the loaded pull requests.'),
    );
    await tap(tester, find.text('Load more pull requests'));
    expectOne(find.text('The next page did not load.'));
    expectOne(find.text('Add a feature'));
    git.failures.clear();
    await tap(tester, find.text('Retry'));
    expectOne(find.text('Older work'));
    expectNone(find.textContaining('loaded.'));
  });

  testWidgets('an offline agent host keeps the rows of this session, and '
      'another one answers only after a click', (tester) async {
    final (state, _, _) = opened();
    final there = FakeGit(status: gitStatusOf(provider: 'github'))
      ..listed = [summaryOf(number: 8, title: 'Read there')];
    final studio = FakeAgentHost()
      ..environment = 'env-studio'
      ..hostName = 'Studio'
      ..gitProjectList = [
        const BridgeHostProject(
          root: '/srv/api',
          title: 'api',
          remoteUrl: 'https://github.com/acme/api',
        ),
      ]
      ..projectGits['/srv/api'] = there;
    await state.addHost('studio', studio);
    await state.loadStart();
    final memory = MessagesLists();
    addTearDown(memory.dispose);
    Future<void> mount(MessagesLists memory) => mountMessagesList(
      tester,
      state,
      pullRequestViews,
      memory: memory,
      size: _wide,
    );
    await mount(memory);
    state.failHost(null, 'gone');
    await tester.pumpAndSettle();
    expectOne(find.text('Add a feature'));
    expectOne(
      find.text('Can’t reach This Mac. Showing the last pull requests loaded.'),
    );
    expect(there.calls, isEmpty);

    await tester.pumpWidget(const SizedBox.shrink());
    await mount(memory);
    expectOne(find.text('Add a feature'));
    final offer = find.text('Read through ${state.hostNameOf('studio')}');
    await tap(tester, offer);
    expectOne(find.text('Read there'));
    expectNone(find.text('Add a feature'));

    await tester.pumpWidget(const SizedBox.shrink());
    final restarted = MessagesLists();
    addTearDown(restarted.dispose);
    await mount(restarted);
    expectNone(find.text('Add a feature'));
    expectOne(find.text('Can’t reach This Mac'));
  });

  testWidgets('Read through and Refresh show nothing of a project that has '
      'another remote by then', (tester) async {
    final (state, _, _) = opened();
    final there = FakeGit(status: gitStatusOf(provider: 'github'))
      ..listed = [summaryOf(number: 8, title: 'Read there')];
    BridgeHostProject at(String remote) =>
        BridgeHostProject(root: '/srv/api', title: 'api', remoteUrl: remote);
    const same = 'https://github.com/acme/api';
    const other = 'https://github.com/other/api';
    final studio = FakeAgentHost()
      ..environment = 'env-studio'
      ..gitProjectList = [at(same)]
      ..projectGits['/srv/api'] = there;
    await state.addHost('studio', studio);
    await state.loadStart();
    await mountMessagesList(tester, state, pullRequestViews, size: _wide);
    state.failHost(null, 'gone');
    await tester.pumpAndSettle();
    final offer = find.text('Read through ${state.hostNameOf('studio')}');
    studio.gitProjectList = [at(other)];
    await tap(tester, offer);
    expect(there.calls, isEmpty);
    expectOne(find.text('Add a feature'));

    studio.gitProjectList = [at(same)];
    await tap(tester, find.byKey(const Key('refresh')));
    await tap(tester, offer);
    expectOne(find.text('Read there'));
    studio.gitProjectList = [at(other)];
    there.calls.clear();
    await tap(tester, find.byKey(const Key('refresh')));
    expect(there.calls, isEmpty);
    expectNone(find.text('Read there'));
    expect(state.notices.value.last.text, contains('another Git remote'));
  });

  testWidgets('a View on this device marks changed filters until it is '
      'updated, and comes back with the search last used', (tester) async {
    final (state, _, git) = opened();
    Map<String, Object?>? saved;
    pullRequestViews.saveTo = (json) async => saved = json;
    await mountMessagesList(tester, state, pullRequestViews, size: _wide);
    await pickIn(tester, 'filter', ['Checks', 'Failing']);
    expectOne(find.text('Open *'));
    await tester.enterText(find.byKey(const Key('repository search')), 'tide');
    await tester.pumpAndSettle();
    expect(git.calls.last, 'list open all failing tide');

    await tester.pumpWidget(const SizedBox.shrink());
    pullRequestViews.restore(saved);
    await mountMessagesList(tester, state, pullRequestViews, size: _wide);
    expect(git.calls.last, 'list open all failing tide');
    expectOne(find.text('tide'));

    await tap(tester, find.text('Open *'));
    await tap(tester, find.text('Update saved view'));
    expectOne(find.text('Open'));
    await tap(tester, find.text('Closed'));
    expect(git.calls.last, 'list closed all');
    await tap(tester, find.text('Open'));
    expect(git.calls.last, 'list open all failing tide');

    await tap(tester, find.byKey(const Key('view add')));
    await tap(tester, find.text('Save current view…'));
    final name = find.byKey(const Key('View name field'));
    await tester.enterText(name, 'open ');
    await tap(tester, find.text('Save'));
    expectOne(find.text('A view with this name already exists.'));
    await tester.enterText(name, 'Tides');
    await tester.pump();
    await tester.testTextInput.receiveAction(.done);
    await tester.pumpAndSettle();
    expect(pullRequestViews.chosen, 'Tides');
    expect(pullRequestViews.saved.last.name, 'Tides');
  });

  testWidgets('a View of the Source with the same repository is copied to '
      'this device, and the Workspace stays as it is', (tester) async {
    final core = CoreRepository(
      tabs: [
        sourceTabOf(.pullRequests, 'Blockers', [('checks', 'failing')]),
      ],
    );
    final workspace = WorkspaceState(core.bridge);
    addTearDown(workspace.dispose);
    await workspace.start(show: false);
    final (state, _, git) = opened(
      project: const BridgeHostProject(
        root: acmeRoot,
        title: 'acme-api',
        remoteUrl: 'git@github.com:open-equilibrium/watershed.git',
      ),
    );
    await state.loadStart();
    await mountMessagesList(
      tester,
      state,
      pullRequestViews,
      workspace: workspace,
      size: _wide,
    );
    await tap(tester, find.byKey(const Key('view add')));
    expectOne(find.text('From Open-Equilibrium/watershed'));
    await tap(tester, find.text('Blockers'));
    expect(git.calls.last, 'list open all failing');
    expect(core.tabsOf(.pullRequests), hasLength(1));
    expect(core.calls.where((call) => call.name.contains('add')), isEmpty);
  });

  testWidgets('a comment being typed stays while the window narrows and the '
      'item is expanded', (tester) async {
    final (state, _, git) = opened();
    git.detail = pullRequestDetailOf(number: 7);
    await mountMessagesList(tester, state, pullRequestViews, size: _wide);
    await tap(tester, find.text('Add a feature'));
    final composer = find.byKey(const Key('pull request composer'));
    await typeInto(tester, composer, 'Half a thought');
    for (final width in [760.0, 420.0, 1240.0]) {
      await tester.binding.setSurfaceSize(Size(width, 900));
      await tester.pumpAndSettle();
      expectOne(inside(composer, find.text('Half a thought')));
    }
    await tap(tester, find.byTooltip('Expand'));
    expectOne(inside(composer, find.text('Half a thought')));
    final reads = git.calls.length;
    await tester.pump(const Duration(minutes: 6));
    expect(git.calls, hasLength(reads));
  });

  testWidgets('⌘F right after opening goes to the search', (tester) async {
    final (state, _, _) = opened();
    await mountMessagesList(tester, state, pullRequestViews, size: _wide);
    await tester.sendKeyDownEvent(.metaLeft);
    await tester.sendKeyEvent(.keyF);
    await tester.sendKeyUpEvent(.metaLeft);
    await tester.pump();
    final search = tester.widget<TextField>(
      find.byKey(const Key('repository search')),
    );
    expect(search.focusNode!.hasFocus, isTrue);
  });

  testWidgets('Sources that cannot be read keep no pull request from showing, '
      'and are read only when + is pressed', (tester) async {
    final core = CoreRepository();
    core.failures['sources'] = 'The Area is not readable';
    final workspace = WorkspaceState(core.bridge);
    addTearDown(workspace.dispose);
    await workspace.start(show: false);
    await tester.pumpAndSettle();
    core.calls.clear();
    final (state, _, _) = opened();
    await mountMessagesList(
      tester,
      state,
      pullRequestViews,
      workspace: workspace,
      size: _wide,
    );
    expectOne(find.text('Add a feature'));
    expect(core.called('sources'), isEmpty);
    await tap(tester, find.byKey(const Key('view add')));
    expectOne(find.text('Save current view…'));
  });

  test('a View copied to a Source leaves out what stays on this device', () {
    final (kept: copied, :lost) = setupForSource(
      .pullRequests,
      const BridgeSourceTabSetup(
        filters: [
          BridgeSourceFilter(field: 'state', value: 'closed'),
          BridgeSourceFilter(field: 'query', value: 'secret project'),
          BridgeSourceFilter(field: 'hidden', value: 'project-1'),
          BridgeSourceFilter(field: 'group', value: 'none'),
        ],
        hidden: [],
        order: [],
      ),
    );
    expect(copied.filters, const [
      BridgeSourceFilter(field: 'state', value: 'closed'),
    ]);
    expect(lost, {'search', 'hidden projects', 'group'});
  });
}
