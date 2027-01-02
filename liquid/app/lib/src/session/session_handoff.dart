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
    final from = thread.handoff.value == move
        ? draftOfThread(thread.key)
        : null;
    main?.showThread?.call();
    await (main ?? this)._openHandoffTarget(move, from);
  }

  Future<void> _openHandoffTarget(BridgeHandoff move, DraftKey? from) async {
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
        return session._failOpen(
          'it is not listed on ${move.label} yet; try again in a moment.',
        );
      }
      session.locate(host, found.address, root);
      if (await session.attach(await host.open(root, threadId)) &&
          from != null) {
        composerDrafts.handoff(from, draftOfThread(session.key));
      }
    } on Object catch (error) {
      session._failOpen(error);
    }
  }
}

extension ThreadHandoff on ThreadSession {
  bool get leaving => switch (handoff.value?.state) {
    .departing || .departed => true,
    .pending || .failed || null => false,
  };

  Future<void> cancelHandoff() => _state.act(
    () => _onHost((host, root, id) => host.handoffCancel(root, id)),
    'keep the thread here',
  );

  Future<String?> declineHandoff(String request) => _reply(
    () => _onHost((host, root, id) => host.handoffDecline(root, id, request)),
  );

  Future<String?> declineLink(String request) => _reply(
    () => _onHost((host, root, id) => host.linkDecline(root, id, request)),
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
