part of 'session_state.dart';

extension SessionHandoff on SessionState {
  Future<HostBackend> targetHost(String environment) async {
    final found = await _linkTo(environment, except: const []);
    return found.link.backend;
  }

  Future<void> finishMove(HostUnfinishedMove unfinished) {
    final (:address, :host, :move, arrived: _) = unfinished;
    return act(() async {
      await host.finishMove(move.thread);
      await unfinishedMoves.read(address);
    }, 'move ${move.agent ?? 'the capability set'} to ${move.label}');
  }

  Future<void> openHandoffTarget(BridgeHandoff move) async {
    if (main case final main?) {
      main.showThread?.call();
      return main.openHandoffTarget(move);
    }
    final threadId = move.threadId;
    if (threadId == null) return;
    final session = ThreadSession._(
      this,
      (environment: move.environmentId, thread: threadId),
      null,
      null,
    );
    _adopt(session);
    try {
      final found = await _linkTo(move.environmentId, except: const []);
      final host = await found.link.backend;
      final listed = (await host.threads()).where(
        (thread) => thread.thread.id == threadId,
      );
      if (session._left) return;
      final root = listed.firstOrNull?.root;
      if (root == null) {
        notify(
          .error,
          'The thread is not listed on ${move.label} yet; try again in a moment.',
        );
        return;
      }
      session.locate(host, found.address, root);
      await session.attach(await host.open(root, threadId));
    } on Object catch (error) {
      if (!session._left) {
        notify(.error, '$openFailure: $error');
      }
    }
  }
}

extension ThreadHandoff on ThreadSession {
  Future<void> cancelHandoff() => _state.act(
    () => _onHost((host, root, id) => host.handoffCancel(root, id)),
    'keep the thread here',
  );

  Future<void> declineHandoff(String request) => _state.act(
    () => _onHost((host, root, id) => host.handoffDecline(root, id, request)),
    'decline the move',
  );

  Future<void> declineLink(String request) => _state.act(
    () => _onHost((host, root, id) => host.linkDecline(root, id, request)),
    'decline the link',
  );

  void _restoreHandoff(BridgeHandoff? move) {
    _handoffReads++;
    final last = handoff.value;
    if (last?.state != move?.state) unawaited(readArrivedRoutines());
    handoff.value = move;
  }

  Future<void> readHandoff() async {
    final session = _session;
    if (session == null) return;
    final read = ++_handoffReads;
    try {
      final snapshot = await session.snapshot();
      if (_left || read != _handoffReads) return;
      _restoreHandoff(snapshot.handoff);
      tools.restore(snapshot);
    } on Object catch (_) {}
  }
}
