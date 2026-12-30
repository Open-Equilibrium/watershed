part of 'session_state.dart';

typedef TransferObservation = ({
  AutomationTransfer job,
  BridgeAutomationTransferStatus status,
});

extension SessionHandoff on SessionState {
  Future<HostBackend> targetHost(String environment) async {
    final found = await _linkTo(environment, except: const []);
    return found.link.backend;
  }

  Future<BridgeAutomationTransferStatus?> transferStatus(
    AutomationTransfer transfer,
  ) => _agents.transferStatus(transfer);

  Future<void> finishMove(UnfinishedMove unfinished) {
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
  Future<AutomationTransfer?> departedTransfer() async {
    final move = handoff.value;
    if (move == null) return null;
    return _state._agents.departedTransfer(move);
  }

  Future<AutomationTransfer?> arrivedTransfer({
    void Function(String)? onArrival,
  }) async {
    final environment = key.environment;
    if (environment == null) return null;
    return _state._agents.arrivedTransfer(
      environment,
      key.thread,
      onArrival: onArrival,
    );
  }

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
    _readingHandoff = false;
    final last = handoff.value;
    if (last?.state != move?.state) unawaited(readArrivedRoutines());
    if (last?.handoffId != move?.handoffId ||
        last?.threadId != move?.threadId ||
        last?.environmentId != move?.environmentId ||
        last?.state != move?.state) {
      automationTransfer.value = null;
    }
    handoff.value = move;
    unawaited(_readTransfer());
  }

  String? get _transferEnvironment => handoff.value?.state == .departed
      ? handoff.value?.environmentId
      : key.environment;

  Future<void> _readTransfer() async {
    if (_left ||
        _session == null ||
        readOnly ||
        _readingHandoff ||
        _held != null) {
      return;
    }
    final read = ++_transferReads;
    try {
      final job = handoff.value?.state == .departed
          ? await departedTransfer()
          : await arrivedTransfer(
              onArrival: (id) {
                if (read != _transferReads || _arrivalId == id) return;
                _arrivalId = id;
                automationTransfer.value = null;
              },
            );
      if (read != _transferReads) return;
      if (job == null) return;
      if (automationTransfer.value?.job != job) automationTransfer.value = null;
      final status = await _state.transferStatus(job);
      if (read != _transferReads || status == null) return;
      final observation = (job: job, status: status);
      if (status != .pending) _settledTransfer = observation;
      automationTransfer.value = _settledTransfer?.job == job
          ? _settledTransfer
          : observation;
    } on Object catch (_) {}
  }

  Future<void> readHandoff() async {
    final session = _session;
    if (session == null) return;
    final read = ++_handoffReads;
    _transferReads++;
    _readingHandoff = true;
    try {
      final snapshot = await session.snapshot();
      if (_left || read != _handoffReads) return;
      _restoreHandoff(snapshot.handoff);
      tools.restore(snapshot);
    } on Object catch (_) {
      if (read == _handoffReads) _readingHandoff = false;
    }
  }
}
