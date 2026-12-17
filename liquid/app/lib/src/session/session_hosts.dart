part of 'session_state.dart';

typedef GitPages = ({
  GitBackend git,
  String? project,
  List<String> projects,
  GitBackend Function(String root) checkout,
});

extension SessionHosts on SessionState {
  OwnConnection _ownConnection(String? address) =>
      OwnConnection(connectTo, address);

  Future<({HostLink link, String? address})> _linkTo(
    String environment, {
    required List<String?> except,
  }) async {
    for (final address in _agents.connected) {
      if (except.contains(address)) continue;
      final link = VerifiedLink(_ownConnection(address), environment);
      try {
        await link.backend;
        return (link: link, address: address);
      } on Object {
        link.drop();
      }
    }
    return (link: UnreachableLink(environment), address: null);
  }

  Future<HostBackend> connectTo(String? address) {
    final open = openHost;
    if (open == null) {
      throw StateError(
        'Liquid cannot open its own connection to ${hostNameOf(address)}.',
      );
    }
    return open(address);
  }

  bool answers(String? address) => _agents.answers(address);

  HostBackend? get _viewProject =>
      _agents[thread.draft ? thread.startHostAddress : thread.address];

  HostBackend _connected(String? address) =>
      _agents[address] ?? (throw StateError(_unanswered(address)));

  String? environmentOf(String? address) => _agents.environmentOf(address);

  String _environmentFor(String? address) =>
      environmentOf(address) ?? (throw StateError(_unanswered(address)));

  String _unanswered(String? address) =>
      hostProblems.value[address] ??
      'Liquid is not connected to the agent host.';

  Future<void> readSnoozePresets() async {
    final host = startHost;
    if (host == null) return;
    try {
      snoozePresets.value = (await host.hostSettings()).snoozePresets;
    } on Object catch (_) {}
  }

  Future<void> loadStart() async {
    unawaited(readSnoozePresets());
    final listing = ++_listings;
    final lists = await Future.wait([
      for (final address in _agents.connected) _listSessions(address),
    ]);
    if (listing == _listings) {
      final sorted = [for (final list in lists) ...list].indexed.toList()
        ..sort((left, right) {
          final newer = (right.$2.thread.updatedMs ?? 0).compareTo(
            left.$2.thread.updatedMs ?? 0,
          );
          return newer != 0 ? newer : left.$1.compareTo(right.$1);
        });
      recent.value = [for (final (_, listed) in sorted) listed];
      unawaited(agents.load());
    }
    final draft = thread;
    try {
      final view = _viewProject;
      if (view != null) {
        final listed = await view.providers();
        final starred = await view.favorites();
        draft.providers.value = listed;
        draft.favorites.value = starred;
        draft.model.value ??= _offeredDefault(listed) ?? _firstModel(listed);
      }
      final start = _agents[draft.startHostAddress];
      final root = draft.startRoot.value;
      if (draft.base.value == null && start != null && root != null) {
        final git = start.git(root);
        if ((await git.status()).repository) {
          final refs = await git.refs('', limit: 200);
          draft.base.value = refs.refs
              .where((r) => r.default_)
              .firstOrNull
              ?.name;
        }
      }
    } on Object catch (error) {
      notify(NoticeLevel.error, 'Could not read the threads: $error');
    }
  }

  Future<List<HostThread>> _listSessions(String? address) async {
    final host = _agents[address];
    if (host == null) return const [];
    if (!_agents.hasName(address)) {
      try {
        _agents.setName(address, await host.environmentName());
      } on Object catch (_) {}
    }
    try {
      return [
        for (final listed in await host.threads())
          HostThread(
            address: address,
            root: listed.root,
            thread: listed.thread,
            machine: _agents.machineOf(address),
          ),
      ];
    } on Object catch (error) {
      if (identical(_agents[address], host)) {
        failHost(address, hostProblem(address, error));
      }
      return const [];
    }
  }

  Future<void> addHost(
    String? address,
    HostBackend host, {
    String? machine,
  }) async {
    final String environment;
    try {
      environment = await host.environmentId();
    } on Object {
      host.close();
      rethrow;
    }
    _agents.put(address, host, machine, environment);
    _setProblem(address, null);
    unawaited(_readGitProjects(address, host));
    _checkoutIfIdle(address);
    final current = thread;
    if (current._lost &&
        current.session != null &&
        address == current.address) {
      unawaited(
        openThread(current.key.thread, address: address, root: current.root!),
      );
    }
    await loadStart();
  }

  Future<List<String>> _readGitProjects(
    String? address,
    HostBackend host,
  ) async {
    final List<String> roots;
    try {
      roots = [for (final project in await host.gitProjects()) project.root];
    } on Object {
      return const [];
    }
    if (!identical(_agents[address], host)) return roots;
    gitProjects.value = {...gitProjects.value, address: roots};
    await gitHosts.mark(address, roots.isNotEmpty);
    return roots;
  }

  Future<GitPages?> gitPages() async {
    final git = thread.git.value;
    final root = thread.draft ? thread.startRoot.value : thread.root;
    if (root != null && await inGitRepository(git)) {
      return (
        git: git.backend,
        project: root,
        projects: const <String>[],
        checkout: (_) => git.backend,
      );
    }
    final address = thread.draft ? thread.startHostAddress : thread.address;
    final host = _agents[address];
    if (host == null) return null;
    final roots =
        gitProjects.value[address] ?? await _readGitProjects(address, host);
    if (roots.isEmpty) return null;
    return (
      git: host.listedGit(roots.first),
      project: null,
      projects: roots,
      checkout: host.listedGit,
    );
  }

  void failHost(String? address, String problem) {
    _agents.close(address);
    _setProblem(address, problem);
    recent.value = [
      for (final listed in recent.value)
        if (listed.address != address) listed,
    ];
    _checkoutIfIdle(address);
    onHostLost?.call(address);
  }

  Future<void> removeHost(String? address) async {
    if (!thread.draft && thread.address == address) newSession();
    _agents.close(address);
    _setProblem(address, null);
    gitProjects.value = {...gitProjects.value}..remove(address);
    unawaited(gitHosts.mark(address, false));
    _checkoutIfIdle(address);
    await loadStart();
  }

  Future<void> startOn(String? address) async {
    final draft = _startDraft;
    if (address != draft.startAddress && draft.startRoot.value != null) {
      chooseStartRoot(null);
    }
    draft.startAddress = address;
    draft.worktree.value = null;
    draft.base.value = null;
    draft.issue.value = null;
    if (thread.draft) {
      thread.model.value = null;
      _showStartCheckout();
    }
    await loadStart();
  }

  void _setProblem(String? address, String? problem) {
    _agents.setProblem(address, problem);
    _updateSessionProblem();
  }

  void _updateSessionProblem() => sessionProblem.value = thread.session == null
      ? null
      : hostProblems.value[thread.address];

  void _showStartCheckout() {
    final root = thread.startRoot.value;
    final host = _agents[thread.startHostAddress];
    thread._setGit(
      root == null || host == null ? const NoCheckout() : host.git(root),
    );
  }

  void _checkoutIfIdle(String? address) {
    if (address == thread.startHostAddress && thread.draft) {
      _showStartCheckout();
    }
  }
}

BridgeModelChoice? _firstModel(List<BridgeProvider> providers) {
  for (final provider in providers) {
    if (!provider.available || provider.models.isEmpty) continue;
    return BridgeModelChoice(
      instance: provider.instance,
      model: provider.models.first.id,
      optionIds: const [],
      values: const [],
    );
  }
  return null;
}
