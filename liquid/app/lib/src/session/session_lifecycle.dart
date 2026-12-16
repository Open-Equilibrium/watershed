part of 'session_state.dart';

extension SessionLifecycle on SessionState {
  Future<void> newSession({bool builtIn = false}) async {
    agents.composing.value = false;
    nextBuiltIn.value = builtIn;
    _switchRequests++;
    final left = _session != null;
    final from = left ? _sessionAddress : _startHostAddress;
    open.value = null;
    _syncDraftKey();
    _detach();
    worktree.value = null;
    if (left) permissions.value = defaultPermissions;
    if (from != _startHostAddress) {
      model.value = null;
    } else if (_offeredDefault(providers.value) case final choice?) {
      model.value = choice;
    }
    _showStartCheckout();
    unawaited(loadStart());
  }

  Future<bool> openThread(String id, {String? address, required String root}) =>
      _openThread(
        id,
        address: address,
        root: root,
        wanted: () => true,
        atClick: true,
      );

  Future<bool> _openThread(
    String id, {
    String? address,
    required String root,
    required bool Function() wanted,
    String draft = '',
    required bool atClick,
  }) async {
    agents.composing.value = false;
    final ThreadKey key;
    try {
      key = (
        environment:
            environmentOf(address) ?? await _environmentWhenLearned(address),
        thread: id,
      );
    } on Object catch (error) {
      notify(NoticeLevel.error, 'Could not open the thread: $error');
      return false;
    }
    if (atClick) {
      open.value = key;
      _syncDraftKey();
      _detach();
    }
    final switchRequest = ++_switchRequests;
    try {
      final host = _connected(address);
      return await _attach(
        await host.open(root, id),
        switchRequest,
        host,
        address,
        root,
        wanted,
        draft: draft,
      );
    } on Object catch (error) {
      notify(NoticeLevel.error, 'Could not open the thread: $error');
      return false;
    }
  }

  Future<bool> askAgent(
    HostAgent hosted,
    String draft,
    bool Function() wanted,
  ) async {
    _connected(hosted.address);
    if (!wanted()) return false;
    return _openThread(
      hosted.agent.thread,
      address: hosted.address,
      root: hosted.agent.root,
      wanted: wanted,
      draft: draft,
      atClick: false,
    );
  }

  bool isOpenThread(HostThread listed) {
    final key = open.value;
    return key != null &&
        key.thread == listed.thread.id &&
        key.environment == environmentOf(listed.address);
  }

  bool isNoProject(HostThread listed) => isNoProjectRoot(listed.root);

  bool isNoProjectRoot(String root) =>
      (folders?.holds(root) ?? false) || ThreadFolders.isNoProjectFolder(root);

  Future<void> openRelated(String id) async {
    final root =
        recent.value
            .where(
              (listed) =>
                  listed.thread.id == id && listed.address == _sessionAddress,
            )
            .firstOrNull
            ?.root ??
        _sessionRoot;
    if (root == null) {
      notify(
        NoticeLevel.error,
        'Could not open that thread: its folder is unknown.',
      );
      return;
    }
    await openThread(id, address: _sessionAddress, root: root);
  }

  Future<void> openSource(String id, {required String environment}) async {
    final current = _agents[_sessionAddress];
    if (session?.id == id &&
        current != null &&
        environmentOf(_sessionAddress) == environment) {
      return;
    }
    final switchRequest = ++_switchRequests;
    try {
      for (final address in _agents.connected) {
        final host = _agents[address];
        if (host == null || environmentOf(address) != environment) {
          continue;
        }
        final listed = await _listedThread(host, id);
        if (listed != null) {
          await _attach(
            await host.open(listed.root, id),
            switchRequest,
            host,
            address,
            listed.root,
            () => true,
          );
          return;
        }
      }
      notify(
        NoticeLevel.error,
        'Could not open that thread: its folder is unknown.',
      );
    } on Object catch (error) {
      notify(NoticeLevel.error, 'Could not open that thread: $error');
    }
  }

  Future<BridgeHostThread?> _listedThread(HostBackend host, String id) async {
    try {
      return (await host.threads())
          .where((entry) => entry.thread.id == id)
          .firstOrNull;
    } on Object {
      return null;
    }
  }

  Future<void> draftFor(BridgeCheckedOut checked) async {
    await newSession();
    worktree.value = checked.worktree;
    newWorktree.value = false;
  }

  Future<bool> _attach(
    SessionBackend next,
    int switchRequest,
    HostBackend host,
    String? address,
    String root,
    bool Function() wanted, {
    String draft = '',
  }) async {
    bool current() =>
        switchRequest == _switchRequests &&
        _stillRegistered(address, host) &&
        wanted();
    if (!current()) {
      next.close();
      return false;
    }
    final String environment;
    final BridgeSubscription subscribed;
    final String title;
    final bool builtIn;
    final BridgeModelChoice? chosen;
    try {
      environment = _environmentFor(address);
      subscribed = await next.subscribe();
      title = await next.title();
      builtIn = await next.builtIn();
      chosen = await next.model();
    } on Object catch (error) {
      next.close();
      notify(NoticeLevel.error, 'Could not open the thread: $error');
      return false;
    }
    if (!current()) {
      next.close();
      return false;
    }
    final key = (environment: environment, thread: next.id);
    open.value = key;
    _syncDraftKey();
    _detach();
    _session = next;
    _showPending();
    threadId.value = next.id;
    if (draft.isNotEmpty) composerDrafts.merge(draftOfThread(key), draft);
    readingChat.value = true;
    _sessionAddress = address;
    _sessionRoot = root;
    lastVisit.value = recent.value
        .where((listed) => listed.thread.id == next.id)
        .firstOrNull
        ?.thread
        .visitedMs;
    _sessionLost = false;
    _updateSessionProblem();
    sessionTitle.value = title;
    sessionBuiltIn.value = builtIn;
    if (chosen != null) model.value = chosen;
    final generation = ++_generation;
    try {
      _setGit(next.git());
      _restore(subscribed.snapshot);
      final events = next.events(subscribed.id);
      _subscription = events.listen(
        _receive,
        onError: (Object error) {
          if (generation == _generation) {
            _sessionLost = true;
            failHost(address, hostProblem(address, error));
          }
        },
      );
    } on Object catch (error) {
      if (generation == _generation) {
        _detach();
        notify(NoticeLevel.error, 'Could not open the thread: $error');
      }
      return false;
    }
    unawaited(readStatistics());
    unawaited(readChanges());
    unawaited(_follow(next, host, generation));
    unawaited(agents.attached(next.id, address));
    unawaited(next.visit().catchError((Object _) {}));
    return true;
  }

  bool _stillRegistered(String? address, HostBackend host) =>
      identical(_agents[address], host);

  void _detach() {
    _generation++;
    handoff.value = null;
    _prefix = const [];
    unawaited(_subscription?.cancel());
    _subscription = null;
    for (final follow in _follows) {
      unawaited(follow.cancel());
    }
    _follows.clear();
    _session?.close();
    agents.detached();
    lastVisit.value = null;
    sessionBuiltIn.value = false;
    _sessionAddress = null;
    _sessionRoot = null;
    _sessionLost = false;
    servers.value = const [];
    repositories.value = const [];
    projectScripts.value = const [];
    automations.value = const [];
    lineage.value = null;
    limits.value = null;
    hostName.value = null;
    _session = null;
    _showPending();
    threadId.value = null;
    _updateSessionProblem();
    _sequence = 0;
    _applied = 0;
    _confirmed = 0;
    _byId.clear();
    _requests.clear();
    items.value = const [];
    runningInstances.value = const [];
    request.value = null;
    requests.value = const [];
    queued.value = const [];
    turns.value = const [];
    totals.value = const SessionTotals();
    statistics.value = null;
    statisticsProblem.value = null;
    contextWindow.value = null;
    sessionTitle.value = null;
    status.value = RunStatus.idle;
    diff.scope.value = const LatestTurn();
    diff.changed.value = null;
    diff.shown.value = null;
  }

  Future<void> _follow(
    SessionBackend next,
    HostBackend host,
    int generation,
  ) async {
    await Future.wait([
      _watch(
        generation,
        'the servers',
        next.servers,
        next.serverChanges,
        (value) => servers.value = value,
      ),
      _readRepositories(generation, next),
      _read(
        generation,
        'the project scripts',
        next.projectScripts,
        (value) => projectScripts.value = value,
      ),
      _watch(
        generation,
        'the scheduled tasks',
        next.automations,
        next.automationChanges,
        (value) => automations.value = value,
      ),
      _watch(
        generation,
        'the related threads',
        next.lineage,
        next.lineageChanges,
        (value) => lineage.value = value,
      ),
      _read(
        generation,
        'the models',
        host.providers,
        (value) => providers.value = value,
      ),
      _read(
        generation,
        'the favorite models',
        host.favorites,
        (value) => favorites.value = value,
      ),
      _read(
        generation,
        'the host name',
        host.environmentName,
        (value) => hostName.value = value,
      ),
    ]);
  }

  Future<void> _readRepositories(int generation, SessionBackend session) =>
      _read(
        generation,
        'the repositories',
        session.repositories,
        (value) => repositories.value = value,
      );

  Future<void> _watch<T>(
    int generation,
    String what,
    Future<T> Function() read,
    Stream<T> Function() changes,
    void Function(T value) set,
  ) => _read(generation, what, read, (value) {
    set(value);
    _follows.add(
      changes().listen(
        set,
        onError: (Object error) {
          if (generation == _generation) {
            notify(NoticeLevel.warning, 'Could not follow $what: $error');
          }
        },
      ),
    );
  });

  Future<void> _read<T>(
    int generation,
    String what,
    Future<T> Function() read,
    void Function(T value) set,
  ) async {
    try {
      final value = await read();
      if (generation == _generation) set(value);
    } on Object catch (error) {
      if (generation == _generation) {
        notify(NoticeLevel.warning, 'Could not read $what: $error');
      }
    }
  }

  void _setGit(GitBackend backend) {
    final previous = git.value;
    git.value = _gitFor(backend);
    previous.dispose();
  }
}
