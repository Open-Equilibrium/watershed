import 'dart:convert';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/git.dart';
import 'package:liquid/src/rust/api/github.dart';
import 'package:liquid/src/rust/api/session.dart';
import 'package:liquid/src/rust/api/source.dart';
import 'package:liquid/src/session/backend.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/theme/theme.dart';
import 'package:liquid/src/workspace/repository_list.dart';
import 'package:liquid/src/workspace/repository_rows.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'fake_backend.dart';
import 'fake_workspace.dart';

void main() {
  testWidgets(
    'a repository list of 50 pull requests opens and merges a refresh',
    (tester) async {
      final git = FakeGit()
        ..listed = [
          for (var number = 1; number <= 50; number++)
            BridgePullRequestSummary(
              number: number,
              title: 'Pull request $number',
              url: 'https://github.com/Open-Equilibrium/watershed/pull/$number',
              state: 'open',
              draft: false,
              base: 'main',
              head: 'branch-$number',
              author: 'octo',
              updated: '2026-11-16T10:00:00.000Z',
              checksState: 'passing',
              reviewDecision: 'approved',
            ),
        ];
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
        ..sourceTabList[_sourceId] = const [
          BridgeSourceTab(
            id: 'open',
            list: BridgeSourceList.pullRequests,
            name: 'Open',
            setup: BridgeSourceTabSetup(
              filters: [BridgeSourceFilter(field: 'state', value: 'open')],
              hidden: [],
              order: [],
            ),
          ),
        ];
      final workspace = WorkspaceState(fake);
      addTearDown(workspace.dispose);
      await tester.binding.setSurfaceSize(const Size(1400, 900));
      final reads = _Reads(git);
      final session = SessionState(FakeAgentHost());
      addTearDown(session.dispose);

      final opened = Stopwatch()..start();
      await tester.pumpWidget(
        MaterialApp(
          theme: liquidTheme(Brightness.light),
          home: Scaffold(
            body: RepositoryListPage(
              state: workspace,
              open: const OpenPage.repository(
                _area,
                _sourceId,
                BridgeSourceList.pullRequests,
              ),
              session: session,
              reads: reads,
              onChangeRepository: () {},
              onRemoveSource: () {},
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      opened.stop();
      expect(find.byKey(const Key('row 1')), findsOneWidget);

      git.listed = [
        ...git.listed,
        BridgePullRequestSummary(
          number: 51,
          title: 'Pull request 51',
          url: 'https://github.com/Open-Equilibrium/watershed/pull/51',
          state: 'open',
          draft: false,
          base: 'main',
          head: 'branch-51',
          updated: '2026-11-16T11:00:00.000Z',
        ),
      ];
      final refreshed = Stopwatch()..start();
      await tester.tap(find.byKey(const Key('refresh')));
      await tester.pumpAndSettle();
      await tester.tap(find.text('1 new pull request'));
      await tester.pumpAndSettle();
      refreshed.stop();
      expect(find.text('1 new pull request'), findsNothing);
      expect(find.byKey(const Key('row 1')), findsOneWidget);

      debugPrint(
        jsonEncode({
          'workload': 'repository list, 50 pull requests',
          'open_and_render_ms': opened.elapsedMicroseconds / 1000,
          'refresh_merge_ms': refreshed.elapsedMicroseconds / 1000,
          'rows': git.listed.length,
        }),
      );
    },
  );
}

const _area = 'area-1';
const _sourceId = 'source-1';

class _Reads implements RepositoryReads {
  _Reads(this.git);

  final FakeGit git;

  @override
  String? get threadsEnvironment => 'env-mac';

  @override
  bool connected(String? environment) => true;

  @override
  String hostName(String? environment) => 'This Mac';

  @override
  String? addressOf(String? environment) => null;

  @override
  Future<RepositoryCheckout?> checkout(
    BridgeSourceRepository repository,
    String? environment,
  ) async => (git: git, root: '/work/watershed');

  @override
  Future<BridgeGitHubRepositoryLookup> lookup(
    BridgeSourceRepository repository,
    String? environment,
  ) async => const BridgeGitHubRepositoryLookup();

  @override
  Future<BridgeGitHubStatus> githubStatus(String? environment) async =>
      const BridgeGitHubStatus(
        state: BridgeGitHubState.signedIn,
        login: 'akim',
      );

  @override
  Future<List<BridgeHostThread>> threads(String? environment) async => const [];
}
