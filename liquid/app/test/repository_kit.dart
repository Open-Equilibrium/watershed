import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/third_party/liquid_core.dart';
import 'package:liquid/src/rust/api/git.dart';
import 'package:liquid/src/rust/api/github.dart';
import 'package:liquid/src/rust/api/session.dart';
import 'package:liquid/src/rust/api/source.dart';
import 'package:liquid/src/rust/third_party/meta_harness_core.dart';
import 'package:liquid/src/session/backend.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/workspace/repository_list.dart';
import 'package:liquid/src/workspace/repository_reads.dart';
import 'package:liquid/src/workspace/repository_rows.dart';
import 'package:liquid/src/workspace/source_place.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'core_workspace.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';
import 'steps_kit.dart';

const watershedRepository = SourceRepository(
  owner: 'Open-Equilibrium',
  name: 'watershed',
);
BridgeIssueListing issuesOf(List<IssueSummary> issues, {ReadProblem? reason}) =>
    BridgeIssueListing(
      issues: issues,
      reason: reason,
      problems: const [],
      projects: const [],
      scopes: const [],
      trackers: const [],
      nextCursors: const [],
    );

BridgeSourceTab sourceTabOf(
  BridgeSourceList list,
  String name, [
  List<(String, String)> filters = const [],
]) => BridgeSourceTab(
  id: '',
  list: list,
  name: name,
  setup: SourceTabSetup(
    filters: [
      for (final (field, value) in filters)
        SourceFilter(field: field, value: value),
    ],
    hidden: const [],
    order: const [],
  ),
);

Finder rowOf(int number) => find.byWidgetPredicate(
  (widget) => switch (widget) {
    InkWell(key: ValueKey<RowTarget>(:final value)) => value.item == '$number',
    _ => false,
  },
);

Finder rowMenuOf(int number) => inside(rowOf(number), find.byTooltip('More'));

PullRequestSummary prOf(
  int number,
  String title, {
  String repository = 'Open-Equilibrium/watershed',
  String checksState = 'passing',
  String? url,
  String state = 'open',
  String created = '',
  bool draft = false,
  bool conflicting = false,
  String? project,
}) => PullRequestSummary(
  project: project,
  authored: false,
  conflicting: conflicting,
  created: created,
  labels: const [],
  reviewRequested: false,
  number: number,
  title: title,
  url: url ?? 'https://github.com/$repository/pull/$number',
  state: state,
  draft: draft,
  base: 'main',
  head: 'branch-$number',
  author: 'octo',
  updated: '2026-11-16T10:00:00.000Z',
  checksState: checksState,
  reviewDecision: 'approved',
  repository: repository,
);

class CoreRepository({List<BridgeSourceTab>? tabs, String? readThrough})
    extends CoreWorkspace {
  this {
    now((bridge) => bridge.setReadThrough(sourceId: source, host: readThrough));
    if (tabs != null) _show(tabs);
  }

  late final String area = now(
    (bridge) => bridge.apply(mutation: mutation(.createArea, text: 'Library')),
  ).area!;
  late final String source = addRepository(area, watershedRepository);

  void _show(List<BridgeSourceTab> tabs) {
    for (final tab in tabsOf(tabs.first.list)) {
      now((bridge) => bridge.removeSourceTab(sourceId: source, tabId: tab.id));
    }
    String? after;
    for (final BridgeSourceTab(:list, :name, :setup) in tabs) {
      after = now(
        (bridge) => bridge.addSourceTab(
          sourceId: source,
          after: after,
          list: list,
          name: name,
          tabSetup: setup,
        ),
      );
    }
    calls.clear();
  }

  List<BridgeSourceTab> tabsOf(BridgeSourceList list) => [
    for (final tab in now((bridge) => bridge.sourceTabs(sourceId: source)))
      if (tab.list == list) tab,
  ];

  String tab(String name, [BridgeSourceList list = .pullRequests]) =>
      tabsOf(list).singleWhere((tab) => tab.name == name).id;

  Iterable<SourceTabSetup> get savedSetups =>
      called('update_source_tab')
          .map((args) => args['tabSetup'] as SourceTabSetup);

  OpenPage page({
    BridgeSourceList list = .pullRequests,
    String? tab,
    RepositoryRow? peek,
  }) => .repository(area, source, list, tab: tab, peek: peek);
}

Future<void> mountRepositoryList(
  WidgetTester tester,
  WorkspaceState workspace,
  OpenPage open, {
  SessionState? session,
  RepositoryReads? reads,
  VoidCallback? onChangeRepository,
  VoidCallback? onRemoveSource,
}) async {
  final reader = session ?? SessionState(FakeAgentHost());
  if (session == null) addTearDown(reader.dispose);
  await tester.binding.setSurfaceSize(const Size(1400, 900));
  await showAlone(
    tester,
    Scaffold(
      body: RepositoryListPage(
        open: open,
        place: () => SourcePlace(
          state: workspace,
          open: open,
          session: reader,
          reads: reads,
          onChangeRepository: onChangeRepository ?? () {},
          onRemoveSource: onRemoveSource ?? () {},
        ),
      ),
    ),
  );
  await tester.pumpAndSettle();
}

class FakeReads(final FakeGit git, {var bool hasCheckout = true})
    implements RepositoryReads {
  var root = '/work/watershed';
  final checkedAt = <String?>[];
  final hosts = {'env-mac': 'This Mac', 'env-build': 'Build box'};
  final lookups = <String, GitHubRepositoryLookup>{};
  Completer<void>? lookupGate;
  Completer<void>? checkoutGate;
  Completer<void>? threadsGate;
  Object? threadsError;
  BridgeGitHubStatus status = const BridgeGitHubStatus(
    state: .signedIn,
    login: 'akim',
  );

  @override
  String? get threadsEnvironment => 'env-mac';

  @override
  Future<GitHubRepositoryLookup> lookup(
    SourceRepository repository,
    String? environment,
  ) async {
    await lookupGate?.future;
    return lookups['${repository.owner}/${repository.name}'] ??
        const GitHubRepositoryLookup(reason: .notFound);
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
    SourceRepository repository,
    String? environment,
  ) async {
    checkedAt.add(environment);
    await checkoutGate?.future;
    return hasCheckout
        ? (
            git: git,
            address: addressOf(environment),
            environment: environment,
            root: root,
          )
        : null;
  }

  @override
  Future<BridgeGitHubStatus> githubStatus(String? environment) async => status;

  @override
  Future<List<BridgeHostThread>> threads(
    SourceRepository repository,
    String? environment,
  ) async {
    await threadsGate?.future;
    if (threadsError case final error?) throw error;
    return const [];
  }
}
