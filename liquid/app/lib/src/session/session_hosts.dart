part of 'session_state.dart';

const _notConnected = 'Liquid is not connected to the agent host.';

typedef GitScope = ({
  String? address,
  String? environment,
  String? project,
  List<String> projects,
  String? forge,
  Map<String, String> remotes,
});

class GitPages(final SessionState _state) {
  final _opened = <(String?, String, String), (HostBackend, GitBackend)>{};

  Future<GitScope?> scope() => _state._gitScope();

  GitBackend checkout(GitScope scope, String at) {
    final host = _state._agents.at(scope.address, scope.environment);
    if (host == null) return .unanswered();
    final remote = scope.remotes[at] ?? '';
    final key = (scope.address, at, remote);
    if (_opened[key] case (final from, final git) when identical(from, host)) {
      return git;
    }
    _opened[key]?.$2.close();
    final git = host.listedGit(at, remote: remote);
    _opened[key] = (host, git);
    return git;
  }

  Future<Map<String, String>> remotesOf(
    SourceRepository repository,
    String? address,
  ) async {
    final host = _state._agents[address];
    if (host == null) return {};
    final projects = await host.gitProjects();
    Map<String, String> matching(String wanted) => {
      for (final project in projects)
        if (githubRemoteOf(project.remoteUrl) case final remote?
            when keyOf(remote) == wanted)
          project.root: project.remoteUrl!,
    };
    final direct = matching(keyOf(repository));
    if (direct.isNotEmpty || projects.isEmpty) return direct;
    try {
      final lookup = await host.lookupGithubRepository(
        '${repository.owner}/${repository.name}',
      );
      if (lookup.repository case GitHubRepository(
        renamed: true,
        :final nameWithOwner,
      )) {
        return matching(nameWithOwner.toLowerCase());
      }
    } on Object catch (_) {}
    return direct;
  }

  Future<RepositoryCheckout?> repository(
    SourceRepository repository,
    String? address,
  ) async {
    final environment = _state.environmentOf(address);
    final remotes = await remotesOf(repository, address);
    final root = remotes.keys.firstOrNull;
    if (root == null) return null;
    final git = checkout((
      address: address,
      environment: environment,
      project: root,
      projects: [root],
      forge: 'github',
      remotes: remotes,
    ), root);
    return (git: git, address: address, environment: environment, root: root);
  }

  void close() {
    for (final (_, git) in _opened.values) {
      git.close();
    }
    _opened.clear();
  }
}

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

  Future<void> toggleHostPin(String? address) async {
    final pinned = hostPins.value.contains(address);
    try {
      await hostPins.toggle(address);
    } on Object catch (error) {
      notify(
        .error,
        'Could not ${pinned ? 'unpin' : 'pin'} ${hostNameOf(address)}: '
        '${messageOf(error)}',
      );
    }
  }

  bool answers(String? address) => _agents.answers(address);

  bool reconnects(String? address) =>
      !answers(address) && _reconnecting.contains(address);

  String? get viewAddress => thread.viewAddress;

  HostBackend _connected(String? address) =>
      _agents[address] ?? (throw StateError(_unanswered(address)));

  HostBackend _in(String? environment) =>
      _agents.inEnvironment(environment) ?? (throw StateError(_notConnected));

  String? environmentOf(String? address) => _agents.environmentOf(address);

  String _unanswered(String? address) =>
      hostProblems.value[address] ?? _notConnected;

  void _threadsChanged(String? address) {
    unawaited(_rereadThreads(address));
  }

  void _agentsAnnounced(String? address) {
    unawaited(agents.agentChanged(address));
    _threadsChanged(address);
    for (final SessionState(:thread) in together) {
      if (thread.draft) unawaited(thread.tools.read());
    }
  }

  Future<void> readSnoozePresets() async {
    if (main != null) return;
    final host = startHost;
    if (host == null) return;
    try {
      snoozePresets.value = (await host.hostSettings()).snoozePresets;
    } on Object catch (_) {}
  }

  bool lastAnsweredAt(String? address, String environment) =>
      _agents.lastEnvironmentOf(address) == environment;

  Iterable<({String? address, HostBackend host})> hostsIn(String environment) =>
      [
        for (final address in _agents.connected)
          if (hostOf(address, environment) case final host?)
            (address: address, host: host),
      ];

  ({String? address, HostBackend host})? hostIn(String environment) =>
      hostsIn(environment).firstOrNull;

  HostThread? connectedThread(HostThread listed) => listedThread(
    listed.thread.id,
    hostOf(listed.address, listed.environment),
  );

  Future<HostThread?> findThread(String environment, String id) async {
    final found = hostIn(environment);
    if (found == null) return null;
    final (:address, :host) = found;
    return listedThread(id, host) ??
        (await _listSessions(
          address,
          host,
        ))?.where((listed) => listed.thread.id == id).firstOrNull;
  }

  Future<bool> loadThreads() async {
    if (main case final main?) return main.loadThreads();
    final read = {for (final at in _agents.connected) at: _agents[at]};
    unawaited(agents.load());
    await Future.wait(read.keys.map(loadThreadsOf));
    return _agents.connected.every((at) => identical(_agents[at], read[at]));
  }

  Future<void> loadThreadsOf(String? address) async {
    if (main case final main?) return main.loadThreadsOf(address);
    if (_agents[address] case final host?) {
      unawaited(_readGitProjects(address, host).onError((_, _) => const []));
    }
    await _rereadThreads(address);
  }

  Future<Map<HostThread, Object>> reread(Iterable<HostThread> threads) async {
    if (main case final main?) return main.reread(threads);
    final read = {
      for (final address in {for (final listed in threads) listed.address})
        address: _rereadThreads(address),
    };
    await Future.wait(read.values);
    return {
      for (final listed in threads)
        if (!await read[listed.address]! ||
            environmentOf(listed.address) != listed.environment)
          listed: StateError(_unanswered(listed.address)),
    };
  }

  Future<void> loadStart() async {
    unawaited(readSnoozePresets());
    await Future.wait([loadThreads(), _readStart()]);
  }

  Future<void> _readStart() async {
    final draft = thread;
    final read = ++draft._startReads;
    if (draft.draft) unawaited(draft.tools.read());
    final view = draft.viewHost;
    final address = draft.viewAddress;
    try {
      if (view != null) {
        final favorites = view.favorites()..ignore();
        final listed = await view.providers();
        final starred = await favorites;
        if (!identical(draft.viewHost, view) || read < draft._startShown) {
          return;
        }
        draft._startShown = read;
        draft.providers.value = listed;
        draft.favorites.value = starred;
        draft.model.value ??= startModel(listed);
        if (draft.startRoot.value case final root?
            when draft.draft && draft._projectChoice == .saved) {
          if (!await draft._listedStart(view, root) || draft != thread) return;
          draft._setGit(view.listedGit(root));
        }
        await _standIn(draft, view);
      }
      final git = draft.git.value;
      if (draft.draft &&
          draft.base.value == null &&
          draft.startRoot.value != null &&
          await inGitRepository(git)) {
        final base = await defaultRef(git.backend);
        if (identical(draft.git.value, git) && draft.base.value == null) {
          draft.base.value = draft._usualBase = base;
        }
      }
    } on Object catch (error) {
      if (view != null) {
        if (identical(draft.viewHost, view)) await loadThreadsOf(address);
        if (!identical(draft.viewHost, view)) return;
      }
      notify(.error, 'Could not read the threads: $error');
    }
  }

  Future<void> _standIn(ThreadSession draft, HostBackend host) async {
    final wanted = draft.wantedModel;
    if (wanted == null || !draft.draft || draft._modelPicked) return;
    final root = draft.startRoot.value;
    final BridgeModelFallback? found;
    try {
      found = await host.modelFallback(wanted, root);
    } on Object catch (_) {
      return;
    }
    if (!draft.draft ||
        draft._modelPicked ||
        draft.startRoot.value != root ||
        !identical(draft.viewHost, host) ||
        !identical(draft.wantedModel, wanted)) {
      return;
    }
    draft.model.value = found?.choice ?? wanted;
    draft.fallback.value = found == null
        ? null
        : ModelStandIn(
            wanted: wanted,
            provider: found.provider,
            resetsMs: found.resetsMs?.toInt(),
          );
  }

  void _showThreads() {
    final sorted =
        [
          for (final address in _agents.addresses)
            ...?_threadLists.last(address),
        ].indexed.toList()..sort((left, right) {
          final newer = (right.$2.thread.updatedMs ?? 0).compareTo(
            left.$2.thread.updatedMs ?? 0,
          );
          return newer != 0 ? newer : left.$1.compareTo(right.$1);
        });
    recent.value = [for (final (_, listed) in sorted) listed];
  }

  Future<bool> _rereadThreads(String? address) async {
    var read = false;
    await _threadLists.ask(
      address,
      (host) async {
        final threads = await _listSessions(address, host);
        read = threads != null;
        return threads;
      },
      (threads) => panelMemory.retain(environmentOf(address)!, {
        for (final listed in threads) listed.thread.id,
      }, address: address),
    );
    _showThreads();
    for (final SessionState(:thread) in together) {
      if (thread.address == address &&
          agents.hostedOf(thread) == null &&
          agents.reviewedIn(thread) != null) {
        unawaited(thread.readAgentChanges());
      }
    }
    return read;
  }

  Future<void> _readName(String? address, HostBackend host) async {
    if (_agents.hasName(address)) return;
    try {
      _agents.setName(address, await host.environmentName());
    } on Object catch (_) {}
  }

  Future<List<HostThread>?> _listSessions(
    String? address,
    HostBackend host,
  ) async {
    final environment = _agents.environmentAt(host)!;
    final named = _readName(address, host);
    try {
      final threads = await host.threads();
      await named;
      return [
        for (final listed in threads)
          HostThread(
            host: host,
            address: address,
            environment: environment,
            root: listed.root,
            thread: listed.thread,
            machine: _agents.machineOf(address),
          ),
      ];
    } on Object catch (error) {
      if (identical(_agents[address], host)) {
        failHost(address, hostProblem(address, error));
      }
      return null;
    }
  }

  Future<void> addHost(
    String? address,
    HostBackend host, {
    FutureOr<String?> machine,
    bool Function()? wanted,
  }) async {
    final String environment;
    final String? kind;
    try {
      environment = await host.environmentId();
      kind = machine is Future<String?> ? await machine : machine;
    } on Object {
      host.close();
      rethrow;
    }
    if (wanted != null && !wanted()) return host.close();
    if (_agents.lastEnvironmentOf(address) != environment) {
      _threadLists.forget(address);
      providerStatuses.forget(address);
    }
    _agents.put(address, host, kind, environment);
    _setProblem(address, null);
    for (final state in together) {
      state._hostAnswers(address, host, environment);
    }
    unawaited(readSnoozePresets());
    unawaited(agents.load());
    await Future.wait([
      loadThreadsOf(address),
      for (final state in together)
        if (identical(state.thread.viewHost, host)) state._readStart(),
    ]);
  }

  void _hostAnswers(String? address, HostBackend host, String environment) {
    for (final draft in _drafts) {
      if (draft.startHostAddress == address && draft.startEnvironment == null) {
        draft.startEnvironment = environment;
        (main ?? this)._unsent?.changed();
      }
    }
    _checkoutIfIdle(address);
    final current = thread;
    if (!current.draft && current.host != null && address == current.address) {
      if (environment == current.key.environment) {
        final ThreadSession(:key, :root) = current;
        unawaited(_load(_select(key, host, address: address, root: root)));
      } else if (!current.openFailed.value) {
        current._end('Another agent host answers at this address now.');
      }
    }
  }

  Future<List<String>> _readGitProjects(
    String? address,
    HostBackend host,
  ) async {
    final read = _gitProjectReads[address] =
        (_gitProjectReads[address] ?? 0) + 1;
    bool current() =>
        identical(_agents[address], host) && read == _gitProjectReads[address];
    final List<HostProject> projects;
    try {
      projects = await host.gitProjects();
    } on Object {
      final known = _gitProjects[address];
      if (known == null) rethrow;
      return known;
    }
    final roots = [for (final project in projects) project.root];
    if (!current()) return roots;
    _gitRemotes[address] = {
      for (final project in projects) project.root: ?project.remoteUrl,
    };
    _gitProjects[address] = roots;
    await gitHosts.mark(address, roots.isNotEmpty);
    return roots;
  }

  GitPages gitPages() => GitPages(this);

  Future<GitScope?> _gitScope() async {
    final git = thread.git.value;
    final root = composerRoot;
    final address = viewAddress;
    final host = thread.viewHost;
    if (host == null) return null;
    final environment = _agents.environmentAt(host);
    final single = root != null && await inGitRepository(git);
    final roots = await _readGitProjects(address, host);
    final remotes = {...?_gitRemotes[address]};
    if (single) {
      return (
        address: address,
        environment: environment,
        project: root,
        projects: const <String>[],
        forge: await _forgeOf(git),
        remotes: remotes,
      );
    }
    if (roots.isEmpty) return null;
    return (
      address: address,
      environment: environment,
      project: null,
      projects: roots,
      forge: null,
      remotes: remotes,
    );
  }

  Future<String?> _forgeOf(GitState git) async {
    try {
      final status = git.status.value ?? await git.backend.status();
      return status.provider;
    } on Object {
      return null;
    }
  }

  void failHost(String? address, String problem) {
    if (main case final main?) return main.failHost(address, problem);
    _agents.close(address);
    final reconnects = onHostLost?.call(address) ?? false;
    _reconnecting = {
      ..._reconnecting.where((one) => one != address),
      if (reconnects) address,
    };
    _setProblem(address, problem);
    recent.value = [...recent.value];
    for (final state in together) {
      state._checkoutIfIdle(address);
    }
  }

  Set<String> _environmentsOf(String? address) => {
    ?_agents.lastEnvironmentOf(address),
    ...panelMemory.environmentsAt(address),
  };

  Future<bool> mayRemoveHost(String address) async {
    final lost = _environmentsOf(address)
      ..removeWhere((id) => hostsIn(id).any((host) => host.address != address));
    return await mayCloseFiles?.call((key) => lost.contains(key.environment)) ??
        true;
  }

  Future<void> removeHost(String? address) async {
    if (address != null) {
      for (final state in together) {
        for (final draft in {...state._drafts, state._lastDraft}) {
          if (draft.startAddress != address) continue;
          state._setStartRoot(draft, null, null);
          draft.startAddress = null;
        }
      }
    }
    if (!thread.draft && thread.address == address) newSession();
    _agents.close(address);
    for (final environment in _environmentsOf(address)) {
      if (_agents.inEnvironment(environment) == null) {
        panelMemory.forget(environment);
        final others = {..._agents.addresses, ...hostPins.savedAddresses}
          ..remove(address);
        if (others.every((other) {
          final known = _agents.lastEnvironmentOf(other);
          return known != null && known != environment;
        })) {
          forgetEnvironment(environment);
        }
      }
    }
    _threadLists.forget(address);
    providerStatuses.forget(address);
    _showThreads();
    _setProblem(address, null);
    unawaited(sidebar.forgetHost(address, hostAddresses));
    _gitProjects.remove(address);
    _gitRemotes.remove(address);
    unawaited(gitHosts.mark(address, false));
    for (final state in together) {
      state._checkoutIfIdle(address);
    }
    await loadStart();
  }

  Future<void> startOn(String? address) async {
    final draft = _startDraft;
    if (draft.startRoot.value case final root?
        when !draft.hasStart(address, environmentOf(address), root)) {
      chooseStartRoot(null);
    }
    draft.startAddress = address;
    (main ?? this)._unsent?.changed();
    draft.startEnvironment =
        environmentOf(draft.startHostAddress) ?? draft.startEnvironment;
    draft.worktree.value = null;
    draft.base.value = null;
    draft._clearIssue();
    if (thread.draft) {
      thread._startWith(null);
      _showStartCheckout();
    }
    await loadStart();
  }

  void _setProblem(String? address, String? problem) {
    _agents.setProblem(address, problem);
    for (final state in together) {
      state._updateSessionProblem();
    }
  }

  void _updateSessionProblem() => sessionProblem.value = thread.session == null
      ? null
      : hostProblems.value[thread.address];

  void _showStartCheckout() {
    final root = thread.startRoot.value;
    final host = thread.viewHost;
    thread._setGit(
      root == null || host == null || thread._projectChoice != .chosen
          ? .unanswered()
          : host.git(root),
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
