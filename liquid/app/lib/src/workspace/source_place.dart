import 'dart:async';

import 'package:flutter/widgets.dart';

import '../agent/issue_views.dart';
import '../controls.dart';
import '../rust/api/source.dart';
import '../session/github_remote.dart';
import '../session/session_state.dart';
import 'device_views.dart';
import 'list_place.dart';
import 'lookup.dart';
import 'repository_reads.dart';
import 'repository_rows.dart';
import 'repository_source_actions.dart';
import 'section/section_links.dart' show sourceLinkOf;
import 'workspace_state.dart';

class SourcePlace({
  required final WorkspaceState state,
  required final OpenPage open,
  @override required final SessionState session,
  RepositoryReads? reads,
  required final VoidCallback onChangeRepository,
  required final VoidCallback onRemoveSource,
}) extends ListPlace {
  this {
    state.sources(open.area).addListener(_sourcesChanged);
    _rereads = state.rereads.listen((source) {
      if (source == _id) notifyListeners();
    });
  }

  final RepositoryReads _reads = reads ?? SessionRepositoryReads(session);
  late final StreamSubscription<String> _rereads;
  BridgeSource? _source;
  var _gone = false;

  String get _id => open.source!;

  @override
  BridgeSourceList get kind => open.list!;

  @override
  String get name => _source?.name ?? '';

  @override
  RepositoryCache get lists => state.repositoryLists;

  @override
  void dispose() {
    _gone = true;
    state.sources(open.area).removeListener(_sourcesChanged);
    unawaited(_rereads.cancel());
    super.dispose();
  }

  BridgeSource? _sourceIn(List<BridgeSource> sources) =>
      sources.where((source) => !source.gone).byId(_id);

  void _sourcesChanged() {
    final before = _source?.repository;
    final after = _sourceIn(state.sources(open.area).value)?.repository;
    if (after != null && after != before) notifyListeners();
  }

  @override
  Future<ListScope?> scope() async {
    _source = _sourceIn(await state.workspace.sources(area: open.area));
    final readThrough = await state.workspace.readThrough(sourceId: _id);
    final repository = _source?.repository;
    if (repository == null) return null;
    final environment = readThrough ?? _reads.threadsEnvironment;
    unawaited(_followRename(repository, environment));
    return RepositoryScope(_reads, repository, environment);
  }

  Future<void> _followRename(
    BridgeSourceRepository repository,
    String? environment,
  ) async {
    final now = (await _reads.lookup(repository, environment)).repository;
    final to = now == null ? null : repositoryOf(now.nameWithOwner);
    if (_gone || now == null || !now.renamed || to == null) return;
    try {
      await state.workspace.followRepositoryRename(
        sourceId: _id,
        repositoryTo: to,
      );
    } on Object catch (error) {
      state.report('Liquid did not follow GitHub’s rename: $error');
      return;
    }
    state.inform('Followed GitHub’s rename of the repository.');
    if (!_gone) notifyListeners();
  }

  @override
  String listKey(BridgeSourceTab view) => '$_id/${kind.name}/${view.id}';

  @override
  void lost() => lists.forget(_id);

  @override
  Future<List<CheckoutHost>> hosts(ListScope scope) => checkoutHostsOf(
    session,
    githubKeyOf((scope as RepositoryScope).repository),
  );

  @override
  Future<void> readThrough(CheckoutHost host) =>
      state.setReadThrough(_id, host.environment);

  @override
  List<Widget> goneActions(VoidCallback retry) => [
    SecondaryButton(label: 'Change repository…', onPressed: onChangeRepository),
    SecondaryButton(label: 'Remove Source…', onPressed: onRemoveSource),
  ];

  @override
  void report(String problem) => state.report(problem);

  @override
  Future<List<BridgeSourceTab>> views() async => [
    for (final tab in await state.workspace.sourceTabs(sourceId: _id))
      if (tab.list == kind) tab,
  ];

  @override
  List<ViewCopies> copiesFor(List<BridgeSourceTab> views) => [
    if (kind == .pullRequests)
      (
        from: 'Saved on this device',
        views: [
          for (final view in pullRequestViews.saved)
            if (views.every((held) => held.name != view.name))
              BridgeSourceTab(
                id: view.id,
                list: kind,
                name: view.name,
                setup: setupForSource(kind, view.setup),
              ),
        ],
      ),
    if (kind == .issues)
      (
        from: 'Saved on this device',
        views: [
          for (final view in issueViews.value)
            if (views.every((held) => held.name != view.name))
              BridgeSourceTab(
                id: view.name,
                list: kind,
                name: view.name,
                setup: sourceTabSetupOf(view.filters),
              ),
        ],
      ),
  ];

  @override
  Future<String> add(
    String name,
    BridgeSourceTabSetup setup, {
    required String? after,
  }) => state.workspace.addSourceTab(
    sourceId: _id,
    after: after,
    list: kind,
    name: name,
    tabSetup: setup,
  );

  @override
  Future<void> save(
    BridgeSourceTab view, {
    String? name,
    BridgeSourceTabSetup? setup,
  }) => state.workspace.updateSourceTab(
    sourceId: _id,
    tabId: view.id,
    name: name ?? view.name,
    tabSetup: setup ?? view.setup,
  );

  @override
  Future<void> remove(BridgeSourceTab view) =>
      state.workspace.removeSourceTab(sourceId: _id, tabId: view.id);

  @override
  Future<void> move(String view, String? after) =>
      state.workspace.moveSourceTab(sourceId: _id, tabId: view, after: after);

  @override
  String linkOf(BridgeSourceTab view) =>
      '[${view.name}](${sourceLinkOf(_id, view.list, view.id)})';
}
