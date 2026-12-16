part of 'session_state.dart';

extension SessionHandoff on SessionState {
  Future<HostBackend> targetHost(String environment) async {
    final found = await _linkTo(environment, except: const []);
    return found.link.backend;
  }

  Future<void> cancelHandoff() async {
    final id = _session?.id;
    final root = _sessionRoot;
    if (id == null || root == null) return;
    try {
      await _connected(_sessionAddress).handoffCancel(root, id);
    } on Object catch (error) {
      notify(NoticeLevel.error, 'Could not keep the thread here: $error');
    }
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

  HostThread? get handoffListing {
    final id = _session?.id;
    if (id == null) return null;
    return recent.value
        .where(
          (listed) =>
              listed.thread.id == id && listed.address == _sessionAddress,
        )
        .firstOrNull;
  }

  Future<void> readHandoff() async {
    final session = _session;
    if (session == null) return;
    try {
      final snapshot = await session.snapshot();
      if (identical(session, _session)) handoff.value = snapshot.handoff;
    } on Object catch (_) {}
  }
}
