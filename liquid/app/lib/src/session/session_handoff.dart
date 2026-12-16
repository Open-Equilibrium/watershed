part of 'session_state.dart';

extension SessionHandoff on SessionState {
  Future<HostBackend> targetHost(String environment) async {
    final found = await _linkTo(environment, except: const []);
    return found.link.backend;
  }

  Future<void> openHandoffTarget(BridgeHandoff move) async {
    final threadId = move.threadId;
    if (threadId == null) return;
    final found = await _linkTo(move.environmentId, except: const []);
    final host = await found.link.backend;
    final listed = (await host.threads()).where(
      (thread) => thread.thread.id == threadId,
    );
    final root = listed.firstOrNull?.root;
    if (root == null) {
      notify(
        NoticeLevel.error,
        'The thread is not listed on ${move.label} yet; try again in a moment.',
      );
      return;
    }
    await openThread(threadId, address: found.address, root: root);
  }
}

extension ThreadHandoff on ThreadSession {
  Future<void> cancelHandoff() async {
    final id = _session?.id;
    final root = this.root;
    if (id == null || root == null) return;
    try {
      await _state._connected(address).handoffCancel(root, id);
    } on Object catch (error) {
      _state.notify(
        NoticeLevel.error,
        'Could not keep the thread here: $error',
      );
    }
  }

  HostThread? get handoffListing {
    final id = _session?.id;
    if (id == null) return null;
    return _state.recent.value
        .where((listed) => listed.thread.id == id && listed.address == address)
        .firstOrNull;
  }

  Future<void> readHandoff() async {
    final session = _session;
    if (session == null) return;
    try {
      final snapshot = await session.snapshot();
      if (!_left) handoff.value = snapshot.handoff;
    } on Object catch (_) {}
  }
}
