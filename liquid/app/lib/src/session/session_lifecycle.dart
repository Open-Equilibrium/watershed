part of 'session_state.dart';

extension SessionLifecycle on SessionState {
  Future<void> newSession({bool builtIn = false}) async {
    agents.composing.value = false;
    nextBuiltIn.value = builtIn;
    _switchRequests++;
    final left = _session != null;
    final from = left ? _sessionAddress : _startHostAddress;
    await _detach();
    worktree.value = null;
    if (left) permissions.value = _defaultPermissions;
    if (from != _startHostAddress) model.value = null;
    _showStartCheckout();
    unawaited(loadStart());
  }

  Future<bool> open(String id, {String? address, required String root}) async {
    agents.composing.value = false;
    final switchRequest = ++_switchRequests;
    try {
      final host = _connected(address);
      _attach(await host.open(root, id), switchRequest, host, address, root);
      return switchRequest == _switchRequests;
    } on Object catch (error) {
      notify(NoticeLevel.error, 'Could not open the thread: $error');
      return false;
    }
  }

  Future<bool> askAgent(HostAgent hosted, String draft) async {
    if (draft.isNotEmpty) await _holdAsk(hosted, draft);
    return agents.show(hosted);
  }

  Future<void> _holdAsk(HostAgent hosted, String draft) async {
    final address = hosted.address;
    final thread = hosted.agent.thread;
    final host = _agents[address];
    if (host != null) {
      try {
        _environments[address] = await host.environmentId();
      } on Object catch (_) {}
    }
    final environment = _environments[address];
    if (environment != null) {
      _askDrafts.update(
        (environment, thread),
        (held) => '$held\n\n$draft',
        ifAbsent: () => draft,
      );
    } else if (host != null) {
      _heldAsks.update(
        (address, thread),
        (held) => (host: host, text: '${held.text}\n\n$draft'),
        ifAbsent: () => (host: host, text: draft),
      );
    }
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
    await open(id, address: _sessionAddress, root: root);
  }

  Future<void> draftFor(BridgeCheckedOut checked) async {
    await newSession();
    worktree.value = checked.worktree;
    newWorktree.value = false;
  }

  void _attach(
    SessionBackend next,
    int switchRequest,
    HostBackend host,
    String? address,
    String root,
  ) {
    if (switchRequest != _switchRequests) {
      next.close();
      return;
    }
    unawaited(
      _detach().then((_) async {
        if (switchRequest != _switchRequests ||
            !_stillRegistered(address, host)) {
          next.close();
          return;
        }
        final String environment;
        try {
          environment = await host.environmentId();
        } on Object catch (error) {
          next.close();
          notify(NoticeLevel.error, 'Could not open the thread: $error');
          return;
        }
        if (switchRequest != _switchRequests ||
            !_stillRegistered(address, host)) {
          next.close();
          return;
        }
        _session = next;
        _showPending();
        threadId.value = next.id;
        final threadKey = (
          environment: environment,
          thread: next.id,
          newAgent: false,
        );
        _environments[address] = environment;
        _threadDraft = threadKey;
        _syncDraftKey();
        final ask = _askDrafts.remove((environment, next.id));
        if (ask != null) composerDrafts.merge(threadKey, ask);
        final held = _heldAsks.remove((address, next.id));
        if (held != null && identical(held.host, host)) {
          composerDrafts.merge(threadKey, held.text);
        }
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
        final generation = ++_generation;
        try {
          _setGit(next.git());
          final subscribed = await next.subscribe();
          if (generation != _generation) return;
          if (generation != _generation) return;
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
          final titleRead = ++_titleReads;
          final title = await next.title();
          if (generation != _generation) return;
          if (titleRead == _titleReads) sessionTitle.value = title;
          sessionBuiltIn.value = await next.builtIn();
          if (generation != _generation) return;
          final chosen = await next.model();
          if (generation != _generation) return;
          if (chosen != null) model.value = chosen;
        } on Object catch (error) {
          if (generation == _generation) {
            await _detach();
            notify(NoticeLevel.error, 'Could not open the thread: $error');
          }
          return;
        }
        unawaited(readStatistics());
        unawaited(readChanges());
        unawaited(_follow(next, host, generation));
        unawaited(agents.attached(next.id, address));
        unawaited(next.visit().catchError((Object _) {}));
      }),
    );
  }

  bool _stillRegistered(String? address, HostBackend host) =>
      identical(_agents[address], host);

  Future<void> _detach() async {
    _generation++;
    handoff.value = null;
    _prefix = const [];
    await _subscription?.cancel();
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
    _threadDraft = null;
    _syncDraftKey();
    _updateSessionProblem();
    _sequence = 0;
    _applied = 0;
    _confirmed = 0;
    _byId.clear();
    _requests.clear();
    items.value = const [];
    runningInstances.value = const [];
    request.value = null;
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
