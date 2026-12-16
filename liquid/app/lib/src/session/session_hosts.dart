part of 'session_state.dart';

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
      _agents[_current == null ? _startHostAddress : _current!.address];

  HostBackend _connected(String? address) =>
      _agents[address] ?? (throw StateError(_unanswered(address)));

  String? environmentOf(String? address) => _agents.environmentOf(address);

  Future<String> _environmentWhenLearned(String? address) async {
    await _agents.environmentLearning(address);
    return _environmentFor(address);
  }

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
        if (identical(view, _viewProject)) {
          providers.value = listed;
          favorites.value = starred;
          draft.model.value ??= _offeredDefault(listed) ?? _firstModel(listed);
        }
      }
      final address = _startHostAddress;
      final start = startHost;
      final root = startRoot.value;
      if (base.value == null && start != null && root != null) {
        final refs = await start.git(root).refs('', limit: 200);
        if (_startHostAddress == address && startRoot.value == root) {
          base.value = refs.refs.where((r) => r.default_).firstOrNull?.name;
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
    _agents.put(address, host, machine);
    await _agents.learnEnvironment(address, host);
    _setProblem(address, null);
    _checkoutIfIdle(address);
    final current = _current;
    if (current != null &&
        current._lost &&
        current.session != null &&
        address == current.address) {
      unawaited(
        openThread(current.key!.thread, address: address, root: current.root!),
      );
    }
    await loadStart();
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
    if (_current != null && _current!.address == address) await newSession();
    _agents.close(address);
    _setProblem(address, null);
    _checkoutIfIdle(address);
    await loadStart();
  }

  Future<void> startOn(String? address) async {
    if (address != _startAddress && startRoot.value != null) {
      chooseStartRoot(null);
    }
    _startAddress = address;
    worktree.value = null;
    base.value = null;
    if (_current == null) {
      _start.model.value = null;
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
    final root = startRoot.value;
    final host = startHost;
    _start._setGit(
      root == null || host == null ? const NoCheckout() : host.git(root),
    );
  }

  void _checkoutIfIdle(String? address) {
    if (address == _startHostAddress && _current == null) _showStartCheckout();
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
