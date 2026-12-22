import 'dart:async';

import 'package:flutter/foundation.dart';

import '../rust/api/git.dart';
import '../rust/api/github.dart';
import '../rust/api/handoff.dart';
import '../rust/api/source.dart';
import '../session/backend.dart';
import '../session/github_remote.dart';
import '../session/session_state.dart';
import 'workspace_state.dart';

String _trimmedSeparators(String path) =>
    path.replaceFirst(RegExp(r'[/\\]+$'), '');

int _lastSeparator(String text) {
  for (var at = text.length - 1; at >= 0; at--) {
    if (text[at] == '/' || text[at] == r'\') return at;
  }
  return -1;
}

String parentFolder(String path) {
  final trimmed = _trimmedSeparators(path);
  return switch (_lastSeparator(trimmed)) {
    < 0 => '',
    0 => '/',
    final at => trimmed.substring(0, at),
  };
}

String joinPath(String folder, String name) =>
    '${_trimmedSeparators(folder)}/$name';

class RepositoryHost {
  const RepositoryHost({
    required this.backend,
    required this.environment,
    required this.name,
    required this.projects,
    this.status,
    this.problem,
  });

  final HostBackend backend;
  final String environment;
  final String name;
  final List<BridgeHostProject> projects;
  final BridgeGitHubStatus? status;
  final String? problem;

  bool get checkout => projects.isNotEmpty;

  bool get signedIn => status?.state == BridgeGitHubState.signedIn;

  RepositoryHost withStatus(BridgeGitHubStatus next) => RepositoryHost(
    backend: backend,
    environment: environment,
    name: name,
    projects: projects,
    status: next,
  );
}

class ProjectRepository {
  const ProjectRepository(this.repository, this.hosts);

  final BridgeSourceRepository repository;
  final List<RepositoryHost> hosts;

  String get key => keyOf(repository);
}

enum RepositoryFix { readThrough, recheck }

class RepositoryAddModel extends ChangeNotifier {
  RepositoryAddModel({
    required this.sessions,
    required this.workspace,
    required this.area,
    this.parent,
    this.here,
    this.checkGitHub = false,
    this.source,
  });

  final SessionState sessions;
  final WorkspaceState workspace;
  final String area;
  final String? parent;
  final bool Function()? here;
  final bool checkGitHub;
  final String? source;

  List<RepositoryHost> hosts = const [];
  bool loaded = false;
  String? environment;
  String? _cloneEnvironment;
  String query = '';
  BridgeGitHubRepositoryLookup? found;
  bool searching = false;
  final checked = <String>{};
  final cloning = <String>{};
  final failures = <String, String>{};
  bool submitting = false;
  bool done = false;
  String? _folder;
  RepositoryFix? _fix;
  Object? _lookupToken;
  Timer? _timer;
  bool _gone = false;

  RepositoryHost? get readThroughHost =>
      hosts.where((host) => host.environment == environment).firstOrNull;

  RepositoryHost? get cloneHost =>
      hosts
          .where((host) => host.environment == _cloneEnvironment)
          .firstOrNull ??
      readThroughHost;

  List<ProjectRepository> get projects {
    final byKey = <String, ProjectRepository>{};
    for (final host in hosts) {
      for (final project in host.projects) {
        final repository = githubRemoteOf(project.remoteUrl);
        if (repository == null) continue;
        final key = keyOf(repository);
        final known = byKey[key];
        final on = [...?known?.hosts];
        if (!on.contains(host)) on.add(host);
        byKey[key] = ProjectRepository(known?.repository ?? repository, on);
      }
    }
    return byKey.values.toList()..sort((a, b) => a.key.compareTo(b.key));
  }

  List<ProjectRepository> get visibleProjects {
    final needle = query.trim().toLowerCase();
    return [
      for (final project in projects)
        if (needle.isEmpty || project.key.contains(needle)) project,
    ];
  }

  Set<String> get addedKeys => {
    for (final listed in workspace.areas.value)
      for (final source in workspace.sources(listed.id).value)
        if (source.repository case final repository?) keyOf(repository),
  };

  bool isAdded(String key) => addedKeys.contains(key);

  bool hasProject(String key) => projects.any((project) => project.key == key);

  String get folder => _folder ?? _defaultFolder;

  String get _defaultFolder {
    final host = cloneHost;
    return host == null || !host.checkout
        ? ''
        : parentFolder(host.projects.first.root);
  }

  void setFolder(String text) {
    _folder = text;
    _changed();
  }

  BridgeSourceRepository? get typed => repositoryOf(query);

  bool get lookupShown =>
      typed != null &&
      !hasProject(keyOf(typed!)) &&
      (searching || found != null);

  BridgeGitHubRepository? get clonePick {
    final repository = found?.repository;
    final name = repository == null
        ? null
        : repositoryOf(repository.nameWithOwner);
    if (repository == null || name == null) return null;
    final key = keyOf(name);
    return checked.contains(key) && !isAdded(key) && !cloning.contains(key)
        ? repository
        : null;
  }

  List<ProjectRepository> get picks => [
    for (final project in projects)
      if (checked.contains(project.key) && !isAdded(project.key)) project,
  ];

  RepositoryHost _readThroughOf(
    ProjectRepository project,
    String? environment,
  ) =>
      project.hosts
          .where((host) => host.environment == environment)
          .firstOrNull ??
      project.hosts.where((host) => host.signedIn).firstOrNull ??
      project.hosts.first;

  String? readThroughFor(
    BridgeSourceRepository repository,
    String? environment,
  ) {
    final key = keyOf(repository);
    final project = projects.where((project) => project.key == key).firstOrNull;
    return project == null
        ? null
        : _readThroughOf(project, environment).environment;
  }

  String? get blocked {
    if (submitting || cloning.isNotEmpty) return 'Wait until the clone ends';
    if (picks.isEmpty && clonePick == null) return 'Check a repository first';
    if (clonePick != null && folder.trim().isEmpty) {
      return 'Choose a folder to clone into';
    }
    return null;
  }

  String get addLabel => cloning.isNotEmpty
      ? 'Cloning…'
      : submitting
      ? 'Adding…'
      : clonePick != null
      ? 'Clone and add'
      : 'Add';

  List<(RepositoryFix, String)> get fixes {
    final host = readThroughHost;
    if (host == null || host.signedIn) return const [];
    final other = hosts
        .where((candidate) => candidate.checkout && candidate.signedIn)
        .firstOrNull;
    return [
      if (other != null)
        (RepositoryFix.readThrough, 'Read through ${other.name}'),
      (RepositoryFix.recheck, 'Check ${host.name} again'),
    ];
  }

  RepositoryFix? get fix =>
      fixes.any((option) => option.$1 == _fix) ? _fix : fixes.firstOrNull?.$1;

  void chooseFix(RepositoryFix value) {
    _fix = value;
    _changed();
  }

  void chooseHost(String host) {
    final next = hosts
        .where((candidate) => candidate.environment == host)
        .firstOrNull;
    if (next == null) return;
    if (!next.checkout) {
      _cloneEnvironment = host;
      _changed();
      return;
    }
    _cloneEnvironment = null;
    if (next.environment == environment) return;
    environment = host;
    _fix = null;
    _search();
  }

  void toggle(String key) {
    if (isAdded(key) || cloning.contains(key)) return;
    if (!checked.remove(key)) checked.add(key);
    _changed();
  }

  void setQuery(String text) {
    query = text;
    _search();
  }

  Future<void> load() async {
    final read = await Future.wait([
      for (final address in sessions.hostAddresses)
        if (sessions.answers(address)) _read(address),
    ]);
    if (_gone) return;
    final source = this.source;
    final readThrough = source == null
        ? null
        : await workspace.workspace.readThrough(sourceId: source);
    if (_gone) return;
    hosts = [for (final host in read) ?host];
    environment = _initialHost(readThrough);
    if (checkGitHub) {
      checked.addAll([
        for (final project in projects)
          if (!isAdded(project.key)) project.key,
      ]);
    }
    loaded = true;
    _changed();
  }

  Future<void> add() async {
    final host = readThroughHost;
    if (blocked != null || host == null) return;
    submitting = true;
    _changed();
    try {
      await _applyFix(host);
      final current = readThroughHost ?? host;
      final chosen = picks;
      final clone = clonePick;
      if (chosen.isNotEmpty) {
        await workspace.addRepositories(
          area,
          parent: parent,
          here: here,
          repositories: [for (final project in chosen) project.repository],
          hosts: [
            for (final project in chosen)
              _readThroughOf(project, current.environment).environment,
          ],
        );
      }
      if (clone == null) {
        done = true;
      } else {
        _startClone(clone, cloneHost ?? current);
      }
    } finally {
      submitting = false;
      _changed();
    }
  }

  @override
  void dispose() {
    _gone = true;
    _timer?.cancel();
    super.dispose();
  }

  void _changed() {
    if (!_gone) notifyListeners();
  }

  void _search() {
    _timer?.cancel();
    found = null;
    searching = false;
    final token = _lookupToken = Object();
    final repository = typed;
    final host = readThroughHost;
    if (repository != null && host != null && !hasProject(keyOf(repository))) {
      searching = true;
      _timer = Timer(
        const Duration(milliseconds: 300),
        () => unawaited(_lookup(token, repository, host)),
      );
    }
    _changed();
  }

  Future<void> _lookup(
    Object token,
    BridgeSourceRepository repository,
    RepositoryHost host,
  ) async {
    BridgeGitHubRepositoryLookup result;
    try {
      result = await host.backend.lookupGithubRepository(
        '${repository.owner}/${repository.name}',
      );
    } on Object catch (error) {
      result = BridgeGitHubRepositoryLookup(
        reason: BridgeReadProblem.other,
        detail: '$error',
      );
    }
    if (_gone || !identical(token, _lookupToken)) return;
    found = result;
    searching = false;
    _changed();
  }

  Future<RepositoryHost?> _read(String? address) async {
    final host = sessions.hostOf(address);
    final environment = sessions.environmentOf(address);
    if (host == null || environment == null) return null;
    BridgeGitHubStatus? status;
    String? problem;
    var projects = const <BridgeHostProject>[];
    try {
      status = await host.githubStatus();
    } on Object catch (error) {
      problem = '$error';
    }
    try {
      projects = await host.gitProjects();
    } on Object catch (error) {
      problem ??= '$error';
    }
    return RepositoryHost(
      backend: host,
      environment: environment,
      name: sessions.hostNameOf(address),
      projects: projects,
      status: status,
      problem: problem,
    );
  }

  String? _initialHost(String? readThrough) {
    if (hosts.any((host) => host.environment == readThrough)) {
      return readThrough;
    }
    final active = sessions.environmentOf(sessions.viewAddress);
    bool checkout(String? environment) =>
        hosts.any((host) => host.environment == environment && host.checkout);
    if (checkout(active)) return active;
    return hosts.where((host) => host.checkout).firstOrNull?.environment ??
        active ??
        hosts.firstOrNull?.environment;
  }

  Future<void> _applyFix(RepositoryHost host) async {
    if (host.signedIn) return;
    switch (fix) {
      case RepositoryFix.readThrough:
        environment =
            hosts
                .where((candidate) => candidate.checkout && candidate.signedIn)
                .firstOrNull
                ?.environment ??
            environment;
      case RepositoryFix.recheck:
        await _recheck(host);
      case null:
    }
  }

  Future<void> _recheck(RepositoryHost host) async {
    final BridgeGitHubStatus next;
    try {
      next = await host.backend.githubStatus();
    } on Object {
      return;
    }
    if (_gone) return;
    hosts = [
      for (final known in hosts)
        known.environment == host.environment ? known.withStatus(next) : known,
    ];
    _changed();
  }

  void _startClone(BridgeGitHubRepository repository, RepositoryHost host) {
    final name = repositoryOf(repository.nameWithOwner);
    if (name == null) return;
    final key = keyOf(name);
    cloning.add(key);
    failures.remove(key);
    unawaited(
      _clone(key, repository.url, joinPath(folder, name.name), name, host),
    );
  }

  Future<void> _clone(
    String key,
    String remote,
    String path,
    BridgeSourceRepository name,
    RepositoryHost host,
  ) async {
    try {
      await host.backend.cloneProject(remote, path);
      await workspace.addRepositories(
        area,
        parent: parent,
        here: here,
        repositories: [name],
        hosts: [host.environment],
      );
      checked.remove(key);
      done = true;
    } on Object catch (error) {
      failures[key] = '$error';
      if (_gone) {
        workspace.report(
          'Liquid did not add “${name.owner}/${name.name}”: $error',
        );
      }
    } finally {
      cloning.remove(key);
      _changed();
    }
  }
}
