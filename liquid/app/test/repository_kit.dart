import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/git.dart';
import 'package:liquid/src/rust/api/github.dart';
import 'package:liquid/src/rust/api/session.dart';
import 'package:liquid/src/rust/api/source.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/session/backend.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/theme/theme.dart';
import 'package:liquid/src/workspace/repository_list.dart';
import 'package:liquid/src/workspace/repository_reads.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'fake_backend.dart';
import 'fake_workspace.dart';

const repositoryArea = 'area-1';
const repositorySource = 'source-1';
const watershedRepository = BridgeSourceRepository(
  owner: 'Open-Equilibrium',
  name: 'watershed',
);
const watershedSource = BridgeSource(
  id: repositorySource,
  name: 'watershed',
  kind: BridgeSourceKind.repository,
  repository: watershedRepository,
  protected: false,
);

BridgeIssueListing issuesOf(
  List<BridgeIssueSummary> issues, {
  BridgeReadProblem? reason,
}) => BridgeIssueListing(
  issues: issues,
  reason: reason,
  problems: const [],
  projects: const [],
  scopes: const [],
  trackers: const [],
  nextCursors: const [],
);

BridgeSourceTab sourceTabOf(
  String id,
  BridgeSourceList list,
  String name, [
  List<(String, String)> filters = const [],
]) => BridgeSourceTab(
  id: id,
  list: list,
  name: name,
  setup: BridgeSourceTabSetup(
    filters: [
      for (final (field, value) in filters)
        BridgeSourceFilter(field: field, value: value),
    ],
    hidden: const [],
    order: const [],
  ),
);

BridgePullRequestSummary prOf(
  int number,
  String title, {
  String? repository,
  String checksState = 'passing',
}) => BridgePullRequestSummary(
  number: number,
  title: title,
  url: 'https://github.com/Open-Equilibrium/watershed/pull/$number',
  state: 'open',
  draft: false,
  base: 'main',
  head: 'branch-$number',
  author: 'octo',
  updated: '2026-11-16T10:00:00.000Z',
  checksState: checksState,
  reviewDecision: 'approved',
  repository: repository,
);

FakeWorkspace repositoryWorkspace({
  List<BridgeSourceTab>? tabs,
  String? readThrough,
}) {
  final fake = FakeWorkspace()
    ..areas.add(const BridgeArea(id: repositoryArea, name: 'Library'))
    ..pages[repositoryArea] = []
    ..sourceList[repositoryArea] = const [watershedSource]
    ..sourceTabList[repositorySource] =
        tabs ??
        [
          sourceTabOf('open', BridgeSourceList.pullRequests, 'Open', [
            ('state', 'open'),
          ]),
        ];
  if (readThrough != null) fake.readThroughs[repositorySource] = readThrough;
  return fake;
}

Future<void> mountRepositoryList(
  WidgetTester tester,
  WorkspaceState workspace, {
  required SessionState session,
  RepositoryReads? reads,
  OpenPage open = const OpenPage.repository(
    repositoryArea,
    repositorySource,
    BridgeSourceList.pullRequests,
  ),
  VoidCallback? onChangeRepository,
  VoidCallback? onRemoveSource,
}) async {
  await tester.binding.setSurfaceSize(const Size(1400, 900));
  await tester.pumpWidget(
    MaterialApp(
      theme: liquidTheme(Brightness.light),
      home: Scaffold(
        body: RepositoryListPage(
          state: workspace,
          open: open,
          session: session,
          reads: reads,
          onChangeRepository: onChangeRepository ?? () {},
          onRemoveSource: onRemoveSource ?? () {},
        ),
      ),
    ),
  );
  await tester.pumpAndSettle();
}

class FakeReads implements RepositoryReads {
  FakeReads(this.git, {this.hasCheckout = true});

  final FakeGit git;
  bool hasCheckout;
  final checkedAt = <String?>[];
  final checkedNames = <String>[];
  final hosts = {'env-mac': 'This Mac', 'env-build': 'Build box'};
  final lookups = <String, BridgeGitHubRepositoryLookup>{};
  Completer<void>? lookupGate;
  Completer<void>? checkoutGate;
  Completer<void>? threadsGate;
  Object? threadsError;
  BridgeGitHubStatus status = const BridgeGitHubStatus(
    state: BridgeGitHubState.signedIn,
    login: 'akim',
  );

  @override
  String? get threadsEnvironment => 'env-mac';

  @override
  Future<BridgeGitHubRepositoryLookup> lookup(
    BridgeSourceRepository repository,
    String? environment,
  ) async {
    await lookupGate?.future;
    return lookups['${repository.owner}/${repository.name}'] ??
        const BridgeGitHubRepositoryLookup(reason: BridgeReadProblem.notFound);
  }

  @override
  bool connected(String? environment) => hosts.containsKey(environment);

  @override
  String hostName(String? environment) =>
      hosts[environment] ?? 'the agent host';

  String? addressOf(String? environment) =>
      environment == 'env-mac' ? null : environment;

  @override
  Future<RepositoryCheckout?> checkout(
    BridgeSourceRepository repository,
    String? environment,
  ) async {
    checkedAt.add(environment);
    checkedNames.add(repository.name);
    await checkoutGate?.future;
    return hasCheckout
        ? (
            git: git,
            address: addressOf(environment),
            environment: environment,
            root: '/work/watershed',
          )
        : null;
  }

  @override
  Future<BridgeGitHubStatus> githubStatus(String? environment) async => status;

  @override
  Future<List<BridgeHostThread>> threads(
    BridgeSourceRepository repository,
    String? environment,
  ) async {
    await threadsGate?.future;
    if (threadsError case final error?) throw error;
    return const [];
  }
}
