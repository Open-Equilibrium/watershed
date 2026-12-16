part of 'session_state.dart';

extension SessionLifecycle on SessionState {
  Future<void> newSession({bool builtIn = false}) async {
    agents.composing.value = false;
    nextBuiltIn.value = builtIn;
    final previous = thread;
    final left = _current != null;
    final from = left ? _current!.address : _startHostAddress;
    final carried = previous.model.value;
    final kept = previous.permissions.value;
    _adopt(ThreadSession._(this, null, null, null));
    _start.permissions.value = left ? defaultPermissions : kept;
    if (from != _startHostAddress) {
      _start.model.value = null;
    } else if (_offeredDefault(providers.value) case final choice?) {
      _start.model.value = choice;
    } else {
      _start.model.value = carried;
    }
    worktree.value = null;
    _showStartCheckout();
    unawaited(loadStart());
  }

  Future<bool> openThread(
    String id, {
    String? address,
    required String root,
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
    final session = ThreadSession._(this, key, address, root);
    _adopt(session);
    try {
      final host = _connected(address);
      return await session.attach(await host.open(root, id), host);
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
    final ThreadKey key;
    try {
      key = (
        environment:
            environmentOf(hosted.address) ??
            await _environmentWhenLearned(hosted.address),
        thread: hosted.agent.thread,
      );
    } on Object catch (error) {
      notify(NoticeLevel.error, 'Could not open the thread: $error');
      return false;
    }
    final session = ThreadSession._(
      this,
      key,
      hosted.address,
      hosted.agent.root,
    );
    final from = thread;
    try {
      final host = _connected(hosted.address);
      final next = await host.open(hosted.agent.root, hosted.agent.thread);
      return await _openAfterReads(
        session,
        next,
        host,
        from: from,
        wanted: wanted,
        draft: draft,
      );
    } on Object catch (error) {
      notify(NoticeLevel.error, 'Could not open the thread: $error');
      return false;
    }
  }

  Future<bool> _openAfterReads(
    ThreadSession session,
    SessionBackend next,
    HostBackend host, {
    required ThreadSession from,
    bool Function()? wanted,
    String draft = '',
  }) async {
    final opened = await session._readOpened(next);
    if (opened == null) return false;
    if (!identical(thread, from) || (wanted != null && !wanted())) {
      next.close();
      return false;
    }
    _adopt(session);
    if (draft.isNotEmpty) {
      composerDrafts.merge(draftOfThread(session.key!), draft);
    }
    return session._activate(next, opened, host);
  }

  void _adopt(ThreadSession next) {
    thread.leave();
    agents.detached();
    if (next.key == null) {
      _start = next;
      _current = null;
    } else {
      _current = next;
    }
    open.value = next.key;
    current.value = next;
    _syncDraftKey();
    _showPending();
    _updateSessionProblem();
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
                  listed.thread.id == id && listed.address == thread.address,
            )
            .firstOrNull
            ?.root ??
        thread.root;
    if (root == null) {
      notify(
        NoticeLevel.error,
        'Could not open that thread: its folder is unknown.',
      );
      return;
    }
    await openThread(id, address: thread.address, root: root);
  }

  Future<void> openSource(String id, {required String environment}) async {
    final current = _current;
    if (current != null &&
        current.key?.thread == id &&
        current.key?.environment == environment) {
      return;
    }
    final from = thread;
    try {
      for (final address in _agents.connected) {
        final host = _agents[address];
        if (host == null || environmentOf(address) != environment) {
          continue;
        }
        final listed = await _listedThread(host, id);
        if (listed != null) {
          final next = await host.open(listed.root, id);
          await _openAfterReads(
            ThreadSession._(
              this,
              (environment: environment, thread: id),
              address,
              listed.root,
            ),
            next,
            host,
            from: from,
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
}
