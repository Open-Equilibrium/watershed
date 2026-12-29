import 'dart:async';

import 'package:flutter/widgets.dart';

import '../agent/page_notice.dart';
import '../controls.dart';
import '../format.dart';
import '../rust/api/github.dart';
import '../rust/api/session.dart';
import '../rust/api/source.dart';
import '../session/backend.dart';
import '../session/github_remote.dart';
import '../session/session_state.dart';
import '../theme/tokens.g.dart';
import 'device_views.dart';
import 'list_place.dart';
import 'lookup.dart';
import 'repository_rows.dart';
import 'repository_source_actions.dart';
import 'workspace_state.dart';

const _forges = {'github': 'GitHub', 'gitlab': 'GitLab'};

String _lastOf(String root) =>
    root.split(RegExp(r'[/\\]')).lastWhere((part) => part.isNotEmpty);

class const MessagesScope(
  final SessionState session,
  final GitPages pages,
  final GitScope git,
  @override final String host,
) extends ListScope {
  @override
  Object get id =>
      (git.address, git.environment, git.project, git.projects.join('\n'));

  String? get root =>
      git.project ?? (git.projects.length == 1 ? git.projects.single : null);

  @override
  bool get several => root == null;

  @override
  bool get mixed => true;

  String get name => switch (root) {
    final root? => _lastOf(root),
    null => host,
  };

  @override
  String? get forge {
    final named = git.forge;
    if (named != null) return _forges[named.toLowerCase()] ?? named;
    final remote = session.gitRemoteOf(git.address, root);
    return githubRemoteOf(remote) == null ? null : 'GitHub';
  }

  @override
  String get label => several
      ? plural(git.projects.length, 'project')
      : [name, ?forge].join(' on ');

  @override
  String? get environment => git.environment;

  @override
  bool get connected =>
      session.answers(git.address) &&
      session.environmentOf(git.address) == git.environment;

  RepositoryCheckout _at(String root) => (
    git: pages.checkout(git, root),
    address: git.address,
    environment: git.environment,
    root: root,
  );

  @override
  Future<RepositoryCheckout?> checkout() async =>
      _at(root ?? git.projects.first);

  @override
  List<String> projectsOf(RepositoryCheckout checkout) => git.projects;

  @override
  String? projectOf(RepositoryCheckout checkout) => git.project;

  String? _projectOf(RepositoryRow row) => switch (row) {
    PullRequestRow(:final summary) => summary.project ?? root,
    _ => root ?? git.projects.first,
  };

  @override
  String? unopenable(RepositoryRow row) => _projectOf(row) != null
      ? null
      : 'T3 no longer knows the project of pull request #${numberOf(row)}.';

  @override
  OpenCheckout opening(RepositoryRow row, RepositoryCheckout? known) {
    final project = _projectOf(row)!;
    return () async => _at(project);
  }

  @override
  Future<BridgeGitHubStatus> githubStatus() =>
      session.githubStatusOf(git.address);

  @override
  Future<List<BridgeHostThread>> threads() async {
    final roots = {?root, ...git.projects};
    return [
      for (final listed in await session.hostThreadsOf(git.address))
        if (roots.contains(listed.root)) listed,
    ];
  }
}

typedef _Kept = ({GitScope git, String host});

class MessagesLists() {
  final cache = RepositoryCache();
  final _scopes = <(String?, String?), _Kept>{};

  void dispose() => cache.dispose();
}

class MessagesPlace({
  required final MessagesLists memory,
  required final DeviceViews device,
  @override required final SessionState session,
  final WorkspaceState? workspace,
  final VoidCallback? onAddProject,
  @override final VoidCallback? onSettings,
}) extends ListPlace {
  this {
    session.hostProblems.addListener(_hostChanged);
  }

  late final _pages = session.gitPages();
  MessagesScope? _through;
  MessagesScope? _scope;
  Object? _failure;
  ViewCopies? _copies;

  void _hostChanged() {
    final shown = _scope?.git;
    final replaced =
        shown != null &&
        session.answers(shown.address) &&
        session.environmentOf(shown.address) != shown.environment;
    if (!replaced) notifyListeners();
  }

  @override
  BridgeSourceList get kind => device.kind;

  @override
  bool get onDevice => true;

  @override
  String get name => _scope?.name ?? '';

  @override
  RepositoryCache get lists => memory.cache;

  @override
  void dispose() {
    session.hostProblems.removeListener(_hostChanged);
    _pages.close();
    super.dispose();
  }

  @override
  Future<ListScope?> scope() async {
    final opened = (session.viewAddress, session.composerRoot);
    _failure = null;
    _scope = _through;
    if (_scope == null) {
      final GitScope? found;
      try {
        found = await _pages.scope();
      } on Object catch (error) {
        _failure = error;
        return null;
      }
      final kept = found == null
          ? session.answers(opened.$1)
                ? null
                : memory._scopes[opened]
          : memory._scopes[opened] = (
              git: found,
              host: session.hostNameOf(found.address),
            );
      if (kept == null) return null;
      _scope = MessagesScope(session, _pages, kept.git, kept.host);
    }
    _copies = await _copiesOf(_scope!);
    return _scope;
  }

  Future<ViewCopies?> _copiesOf(MessagesScope scope) async {
    final workspace = this.workspace;
    final remote = remoteKeyOf(
      session.gitRemoteOf(scope.git.address, scope.root),
    );
    if (workspace == null || remote == null) return null;
    for (final area in workspace.areas.value) {
      for (final source in await workspace.workspace.sources(area: area.id)) {
        final repository = source.repository;
        if (repository == null || githubKeyOf(repository) != remote) continue;
        return (
          from: 'From ${repository.owner}/${repository.name}',
          views: [
            for (final tab in await workspace.workspace.sourceTabs(
              sourceId: source.id,
            ))
              if (tab.list == kind) tab,
          ],
        );
      }
    }
    return null;
  }

  @override
  Widget missing(VoidCallback retry) {
    final nouns = kind == .issues ? 'issues' : 'pull requests';
    final address = session.viewAddress;
    final problem = session.hostProblems.value[address];
    final (title, detail, action) = switch (_failure) {
      final failure? => (
        'Could not list $nouns.',
        '$failure',
        SecondaryButton(label: 'Retry', onPressed: retry),
      ),
      null when problem != null => (
        'Can’t reach ${session.hostNameOf(address)}',
        problem,
        SecondaryButton(label: 'Retry', onPressed: retry),
      ),
      null => (
        'No Git projects in this workspace',
        'Add a project, and the $nouns from its repository appear here.',
        onAddProject == null
            ? null
            : PrimaryButton(label: 'Add a project', onPressed: onAddProject),
      ),
    };
    return Column(
      mainAxisAlignment: .center,
      spacing: WsMetrics.space2,
      children: [
        TitledNotice(title: title, detail: detail),
        ?action,
      ],
    );
  }

  String get _prefix {
    final git = _scope!.git;
    return Uri.encodeComponent(
      [git.address, git.environment, git.project, ...git.projects].join('\n'),
    );
  }

  @override
  String listKey(BridgeSourceTab view) => '$_prefix/${kind.name}/${view.id}';

  @override
  void lost() => lists.forget(_prefix);

  @override
  Future<List<CheckoutHost>> hosts(ListScope scope) => checkoutHostsOf(
    session,
    remoteKeyOf(
      session.gitRemoteOf((scope as MessagesScope).git.address, scope.root),
    ),
  );

  @override
  Future<void> readThrough(CheckoutHost host) async {
    final from = _scope!;
    final remote = remoteKeyOf(
      session.gitRemoteOf(from.git.address, from.root),
    );
    for (final address in session.hostAddresses) {
      if (session.environmentOf(address) != host.environment) continue;
      for (final project in await session.gitProjectsOf(address)) {
        if (remoteKeyOf(project.remoteUrl) != remote) continue;
        _through = MessagesScope(session, _pages, (
          address: address,
          environment: host.environment,
          project: project.root,
          projects: [project.root],
          forge: from.forge,
          own: null,
        ), host.name);
        return notifyListeners();
      }
    }
    report('${host.name} no longer has this project.');
  }

  @override
  List<Widget> goneActions(VoidCallback retry) => [
    SecondaryButton(label: 'Retry', onPressed: retry),
  ];

  @override
  void report(String problem) => session.notify(.error, problem);

  @override
  Future<List<BridgeSourceTab>> views() async => device.views;

  @override
  String get chosen => device.chosen;

  @override
  String searchOf(String? view) =>
      device.views
          .byId(view)
          ?.setup
          .filters
          .where((filter) => filter.field == 'query')
          .firstOrNull
          ?.value ??
      '';

  @override
  void choose(BridgeSourceTab view) => unawaited(device.choose(view.id));

  @override
  bool drifted(BridgeSourceTab view) => device.drifted(view);

  @override
  Future<void> keep(BridgeSourceTab view) => device.keep();

  @override
  List<ViewCopies> copiesFor(List<BridgeSourceTab> views) => [
    if (_copies case (:final from, views: final offered))
      (
        from: from,
        views: [
          for (final view in offered)
            if (views.every((held) => held.name != view.name)) view,
        ],
      ),
  ];

  @override
  Future<String> add(
    String name,
    BridgeSourceTabSetup setup, {
    required String? after,
  }) async {
    await device.add(name, setup);
    return name;
  }

  @override
  Future<void> save(
    BridgeSourceTab view, {
    String? name,
    BridgeSourceTabSetup? setup,
  }) async {
    if (setup != null) await device.draft(view.id, setup);
    if (name == null) return;
    if (nameProblem(name, device.views, renaming: view.id)
        case final problem?) {
      throw StateError(problem);
    }
    await device.rename(view.id, name);
  }

  @override
  Future<void> remove(BridgeSourceTab view) => device.remove(view.id);

  @override
  Future<void> move(String view, String? after) => device.move(view, after);

  @override
  String? linkOf(BridgeSourceTab view) => null;
}
