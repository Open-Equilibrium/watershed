import 'dart:async';

import 'package:flutter/widgets.dart';

import '../controls.dart';
import '../finishing.dart';
import '../rust/third_party/liquid_core.dart';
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
    _hosts.addListener(_hostsChanged);
    _rereads = state.rereads.listen((source) {
      if (source == _id) notifyListeners();
    });
  }

  final RepositoryReads _reads = reads ?? SessionRepositoryReads(session);
  late final StreamSubscription<String> _rereads;
  BridgeSource? _source;
  late final Listenable _hosts = .merge([session.hostProblems, session.recent]);
  String? _environment;
  var _connected = true;
  var _gone = false;
  Future<void> _writes = .value();

  String get _id => open.source!;

  @override
  BridgeSourceList get kind => open.list!;

  @override
  String get name => _source?.name ?? '';

  @override
  Finishing get finishing => state.finishing;

  @override
  RepositoryCache get lists => state.repositoryLists;

  @override
  void dispose() {
    _gone = true;
    state.sources(open.area).removeListener(_sourcesChanged);
    _hosts.removeListener(_hostsChanged);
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

  void _hostsChanged() {
    final before = _connected;
    _connected = _reads.connected(_environment ?? _reads.threadsEnvironment);
    if (_connected && !before) notifyListeners();
  }

  @override
  Future<ListScope?> scope() async {
    _source = _sourceIn(await state.workspace.sources(area: open.area));
    final readThrough = await state.workspace.readThrough(sourceId: _id);
    final repository = _source?.repository;
    if (repository == null) return null;
    final environment = readThrough ?? _reads.threadsEnvironment;
    _environment = environment;
    _connected = _reads.connected(environment);
    unawaited(_followRename(repository, environment));
    return RepositoryScope(_reads, repository, environment);
  }

  Future<void> _followRename(
    SourceRepository repository,
    String? environment,
  ) async {
    final now = (await _reads.lookup(repository, environment)).repository;
    final to = now == null ? null : repositoryOf(now.nameWithOwner);
    if (_gone || now == null || !now.renamed || to == null) return;
    try {
      if (keyOf(repository) != keyOf(to)) {
        final old = await checkoutHostsOf(session, githubKeyOf(repository));
        if (old.isNotEmpty || await _reads.checkout(to, environment) == null) {
          return;
        }
      }
      if (_gone) return;
      await state.workspace.followRepositoryRename(
        sourceId: _id,
        repositoryFrom: repository,
        repositoryTo: to,
      );
    } on Object catch (error) {
      final sources = await state.workspace.sources(area: open.area);
      if (_sourceIn(sources)?.repository != repository) return;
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
    SecondaryButton(label: 'Move to Trash', onPressed: onRemoveSource),
  ];

  @override
  void report(String problem) => state.report(problem);

  @override
  Future<List<BridgeSourceTab>> views() async {
    while (true) {
      final waited = _writes;
      await waited;
      final tabs = await state.workspace.sourceTabs(sourceId: _id);
      if (identical(waited, _writes)) return tabsHeard(kind, tabs);
    }
  }

  Future<T> _write<T>(Future<T> Function() write) {
    final done = _writes.then((_) => write());
    _writes = done.then((_) {}, onError: (_) {});
    return state.track(done);
  }

  @override
  Future<List<ViewCopies>> copies() async => [
    if (switch (kind) {
          .pullRequests => pullRequestViews,
          .issues => issueViews,
          .branches => null,
        }
        case final device?)
      (from: 'Saved on this device', views: device.saved),
  ];

  @override
  Future<String> add(
    String name,
    SourceTabSetup setup, {
    required String? after,
  }) async {
    final (:kept, :lost) = setupForSource(kind, setup);
    final id = await _write(
      () => state.workspace.addSourceTab(
        sourceId: _id,
        after: after,
        list: kind,
        name: name,
        tabSetup: setupTold(kind, kept),
      ),
    );
    if (lost.isNotEmpty) {
      state.inform('$name was copied without its ${lost.join(', ')}.');
    }
    return id;
  }

  @override
  Future<void> save(BridgeSourceTab view) => rename(view, view.name);

  @override
  Future<void> rename(BridgeSourceTab view, String name) => _write(
    () => state.workspace.updateSourceTab(
      sourceId: _id,
      tabId: view.id,
      name: name,
      tabSetup: setupTold(kind, view.setup),
    ),
  );

  @override
  Future<void> remove(BridgeSourceTab view) => _write(
    () => state.workspace.removeSourceTab(sourceId: _id, tabId: view.id),
  );

  @override
  Future<void> move(String view, String? after) => _write(
    () =>
        state.workspace.moveSourceTab(sourceId: _id, tabId: view, after: after),
  );

  @override
  String linkOf(BridgeSourceTab view) =>
      '[${view.name}](${sourceLinkOf(_id, view.list, view.id)})';
}
