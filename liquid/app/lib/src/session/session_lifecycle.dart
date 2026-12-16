part of 'session_state.dart';

extension SessionLifecycle on SessionState {
  ThreadSession _newDraft() => ThreadSession._(
    this,
    (environment: environmentOf(_startHostAddress), thread: _newThreadId()),
    null,
    null,
    draft: true,
  );

  void _rekeyDraft(ThreadSession draft, String? address) {
    final from = draftOfThread(draft.key);
    draft.key = (environment: environmentOf(address), thread: draft.key.thread);
    composerDrafts.rekey(from, draftOfThread(draft.key));
    open.value = thread.key;
  }

  void newSession({bool builtIn = false}) {
    agents.composing.value = false;
    nextBuiltIn.value = builtIn;
    final previous = thread;
    final left = !previous.draft;
    final from = left ? previous.address : _startHostAddress;
    final carried = previous.model.value;
    final kept = previous.permissions.value;
    final next = _newDraft();
    _adopt(next);
    next.permissions.value = left ? defaultPermissions : kept;
    if (from != _startHostAddress) {
      next.model.value = null;
    } else if (_offeredDefault(providers.value) case final choice?) {
      next.model.value = choice;
    } else {
      next.model.value = carried;
    }
    worktree.value = null;
    _showStartCheckout();
    unawaited(loadStart());
  }

  Future<bool> openThread(
    String id, {
    String? address,
    required String root,
    String draft = '',
    bool renameOnAttach = false,
  }) async {
    agents.composing.value = false;
    final ThreadSession session;
    try {
      session = ThreadSession._(
        this,
        (environment: _environmentFor(address), thread: id),
        address,
        root,
      );
    } on Object catch (error) {
      notify(NoticeLevel.error, 'Could not open the thread: $error');
      return false;
    }
    session.renameOnAttach = renameOnAttach;
    _adopt(session);
    if (draft.isNotEmpty) {
      composerDrafts.merge(draftOfThread(session.key), draft);
    }
    try {
      final host = _connected(address);
      return await session.attach(await host.open(root, id), host);
    } on Object catch (error) {
      if (!session._left) {
        notify(NoticeLevel.error, 'Could not open the thread: $error');
      }
      return false;
    }
  }

  void _adopt(ThreadSession next) {
    thread.leave();
    _current = next;
    open.value = next.key;
    current.value = next;
    _syncDraftKey();
    _showPending();
    _updateSessionProblem();
  }

  bool isOpenThread(HostThread listed) {
    final key = open.value;
    return key.thread == listed.thread.id &&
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
    final current = thread;
    if (current.key.thread == id && current.key.environment == environment) {
      return;
    }
    final hosts = [
      for (final address in _agents.connected)
        if (environmentOf(address) == environment) address,
    ];
    final session = ThreadSession._(
      this,
      (environment: environment, thread: id),
      hosts.firstOrNull,
      null,
    );
    _adopt(session);
    try {
      for (final address in hosts) {
        final host = _agents[address];
        if (host == null) continue;
        final listed = await _listedThread(host, id);
        if (session._left) return;
        if (listed == null) continue;
        session.locate(address, listed.root);
        await session.attach(await host.open(listed.root, id), host);
        return;
      }
      if (!session._left) {
        notify(
          NoticeLevel.error,
          'Could not open that thread: its folder is unknown.',
        );
      }
    } on Object catch (error) {
      if (!session._left) {
        notify(NoticeLevel.error, 'Could not open that thread: $error');
      }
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

  void draftFor(BridgeCheckedOut checked) {
    newSession();
    worktree.value = checked.worktree;
    newWorktree.value = false;
  }
}
