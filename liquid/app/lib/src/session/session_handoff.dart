part of 'session_state.dart';

/// Moves of the open thread, as T3 Code reports them. T3 owns the move; Liquid starts it, cancels
/// a pending one, and opens the thread where it departed.
extension SessionHandoff on SessionState {
  /// The agent host of the linked machine [environment], reached through a verified link.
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

  /// Opens the thread on the machine its move departed to, once that machine lists it.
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
    await open(threadId, address: found.address, root: root);
  }

  /// The listing of the open thread, so that its move can be started again.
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
    } on Object catch (_) {
      // The next thread change reads it again.
    }
  }
}
