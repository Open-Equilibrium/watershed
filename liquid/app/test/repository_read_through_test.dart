import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/git.dart';
import 'package:liquid/src/rust/api/handoff.dart';
import 'package:liquid/src/rust/api/source.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/theme/theme.dart';
import 'package:liquid/src/workspace/repository_list.dart';
import 'package:liquid/src/workspace/repository_reads.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'fake_backend.dart';
import 'fake_workspace.dart';

const _area = 'area-1';
const _sourceId = 'source-1';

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

const _watershedProject = BridgeHostProject(
  root: '/work/watershed',
  title: 'watershed',
  remoteUrl: 'https://github.com/Open-Equilibrium/watershed.git',
);

void main() {
  test('the checkouts repository reads open close with the session', () async {
    final git = FakeGit();
    final session = SessionState(FakeAgentHost());
    await session.addHost(
      'ws://build.local:3774',
      FakeAgentHost(git: git)
        ..environment = 'env-build'
        ..gitProjectList = [_watershedProject],
    );
    final checkout = await SessionRepositoryReads(session).checkout(
      const BridgeSourceRepository(
        owner: 'Open-Equilibrium',
        name: 'watershed',
      ),
      'env-build',
    );
    expect(checkout?.root, '/work/watershed');
    await session.dispose();
    expect(git.closed, isTrue);
  });

  testWidgets('a Source reads from the agent host of its Read through host', (
    tester,
  ) async {
    await tester.binding.setSurfaceSize(const Size(1400, 900));
    final macGit = FakeGit()..listed = [_pr(212, 'Mac pull request')];
    final buildGit = FakeGit()..listed = [_pr(218, 'Build pull request')];
    final mac = FakeAgentHost(git: macGit)
      ..gitProjectList = [_watershedProject];
    final build = FakeAgentHost(git: buildGit)
      ..environment = 'env-build'
      ..hostName = 'Build box'
      ..gitProjectList = [_watershedProject];
    final session = SessionState(mac);
    addTearDown(session.dispose);
    await session.addHost('ws://build.local:3774', build);

    final fake = FakeWorkspace()
      ..sourceList[_area] = const [
        BridgeSource(
          id: _sourceId,
          name: 'watershed',
          kind: BridgeSourceKind.repository,
          repository: BridgeSourceRepository(
            owner: 'Open-Equilibrium',
            name: 'watershed',
          ),
          protected: false,
        ),
      ]
      ..sourceTabList[_sourceId] = [
        const BridgeSourceTab(
          id: 'open',
          list: BridgeSourceList.pullRequests,
          name: 'Open',
          setup: BridgeSourceTabSetup(
            filters: [BridgeSourceFilter(field: 'state', value: 'open')],
            hidden: [],
            order: [],
          ),
        ),
      ]
      ..readThroughs[_sourceId] = 'env-build';
    final workspace = WorkspaceState(fake);
    addTearDown(workspace.dispose);
    await tester.pumpWidget(
      MaterialApp(
        theme: liquidTheme(Brightness.light),
        home: Scaffold(
          body: RepositoryListPage(
            state: workspace,
            open: OpenPage.repository(
              _area,
              _sourceId,
              BridgeSourceList.pullRequests,
            ),
            session: session,
            onChangeRepository: () {},
            onRemoveSource: () {},
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();

    expect(find.text('Build pull request'), findsOneWidget);
    expect(find.text('Mac pull request'), findsNothing);
    expect(macGit.calls, isEmpty);
  });

  testWidgets('a Read through host without a checkout offers to read through '
      'a host that has one', (tester) async {
    await tester.binding.setSurfaceSize(const Size(1400, 900));
    final macGit = FakeGit()..listed = [_pr(212, 'Mac pull request')];
    final mac = FakeAgentHost(git: macGit)
      ..gitProjectList = [_watershedProject];
    final build = FakeAgentHost()
      ..environment = 'env-build'
      ..hostName = 'Build box'
      ..gitProjectList = [];
    final session = SessionState(mac);
    addTearDown(session.dispose);
    await session.addHost('ws://build.local:3774', build);
    final fake = FakeWorkspace()
      ..sourceList[_area] = const [
        BridgeSource(
          id: _sourceId,
          name: 'watershed',
          kind: BridgeSourceKind.repository,
          repository: BridgeSourceRepository(
            owner: 'Open-Equilibrium',
            name: 'watershed',
          ),
          protected: false,
        ),
      ]
      ..sourceTabList[_sourceId] = [
        const BridgeSourceTab(
          id: 'open',
          list: BridgeSourceList.pullRequests,
          name: 'Open',
          setup: BridgeSourceTabSetup(
            filters: [BridgeSourceFilter(field: 'state', value: 'open')],
            hidden: [],
            order: [],
          ),
        ),
      ]
      ..readThroughs[_sourceId] = 'env-build';
    final workspace = WorkspaceState(fake);
    addTearDown(workspace.dispose);
    await tester.pumpWidget(
      MaterialApp(
        theme: liquidTheme(Brightness.light),
        home: Scaffold(
          body: RepositoryListPage(
            state: workspace,
            open: OpenPage.repository(
              _area,
              _sourceId,
              BridgeSourceList.pullRequests,
            ),
            session: session,
            onChangeRepository: () {},
            onRemoveSource: () {},
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();

    expect(find.textContaining('No checkout here'), findsOneWidget);
    expect(find.text('Retry'), findsOneWidget);
    await tester.tap(find.text('Read through This Mac'));
    await tester.pumpAndSettle();

    expect(fake.readThroughs[_sourceId], 'env-fake');
    expect(find.text('Mac pull request'), findsOneWidget);
    expect(find.textContaining('No checkout here'), findsNothing);
  });
}
