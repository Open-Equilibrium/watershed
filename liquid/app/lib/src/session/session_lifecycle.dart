part of 'session_state.dart';

extension SessionLifecycle on SessionState {
  ThreadSession _newDraft({
    required String? address,
    required String? root,
    String? base,
    bool newWorktree = true,
  }) {
    final host = root == null ? null : address;
    final next = ThreadSession._(
      this,
      (environment: environmentOf(host), thread: _newThreadId()),
      null,
      null,
      draft: true,
    );
    next.startAddress = address;
    next.startRoot.value = root;
    next.base.value = base;
    next.newWorktree.value = newWorktree;
    _drafts.add(next);
    return next;
  }

  void markStarted(ThreadSession started) {
    started.draft = false;
    _drafts.remove(started);
  }

  void _rekeyDraft(ThreadSession draft, String? address) {
    final from = draft.key;
    draft.key = (environment: environmentOf(address), thread: from.thread);
    if (draft.key == from) return;
    composerDrafts.rekey(draftOfThread(from), draftOfThread(draft.key));
    _moveKept(from, draft.key);
    open.value = thread.key;
  }

  void newSession({
    bool builtIn = false,
    bool agent = false,
    ({String? address, String? root})? start,
  }) {
    agents.composing.value = false;
    final previous = thread;
    final source = _startDraft;
    final chosen = start?.root;
    final root = start == null
        ? source.startRoot.value
        : chosen == null || isNoProjectRoot(chosen)
        ? null
        : chosen;
    final address = start == null ? source.startAddress : start.address;
    final unsent = _unsentDraft(address, root, agent: agent, builtIn: builtIn);
    if (unsent != null) {
      _adopt(unsent);
    } else {
      final left = !previous.draft;
      final carried = previous.model.value;
      final kept = previous.permissions.value;
      final next = _newDraft(
        address: address,
        root: root,
        base: start == null ? source.base.value : null,
        newWorktree: source.newWorktree.value,
      );
      next.builtIn = builtIn;
      _adopt(next);
      next.permissions.value = left || start != null
          ? defaultPermissionsFor(root)
          : kept;
      final from = left ? previous.address : source.startHostAddress;
      if (from != next.startHostAddress) {
        next.model.value = null;
      } else if (_offeredDefault(source.providers.value) case final choice?) {
        next.model.value = choice;
      } else {
        next.model.value = carried;
      }
    }
    _showStartCheckout();
    unawaited(loadStart());
  }

  ThreadSession? _unsentDraft(
    String? address,
    String? root, {
    required bool agent,
    required bool builtIn,
  }) {
    for (final draft in _drafts) {
      if (!draft.starting.value &&
          (agent || !draft.newAgent) &&
          draft.builtIn == builtIn &&
          draft.hasStart(address, root)) {
        return draft;
      }
    }
    return null;
  }

  Future<bool> openThread(
    String id, {
    String? address,
    required String root,
    String draft = '',
    bool renameOnAttach = false,
  }) async {
    agents.composing.value = false;
    final ThreadKey key;
    try {
      key = (environment: _environmentFor(address), thread: id);
    } on Object catch (error) {
      notify(NoticeLevel.error, '$openFailure: $error');
      return false;
    }
    final session = _select(key, address: address, root: root);
    session.renameOnAttach = renameOnAttach;
    if (draft.isNotEmpty) {
      composerDrafts.merge(draftOfThread(session.key), draft);
    }
    return _load(session);
  }

  ThreadSession _select(ThreadKey key, {String? address, String? root}) {
    final session = ThreadSession._(this, key, address, root);
    _adopt(session);
    return session;
  }

  Future<bool> _load(ThreadSession session) async {
    try {
      final host = _connected(session.address);
      return await session.attach(
        await host.open(session.root!, session.key.thread),
        host,
      );
    } on Object catch (error) {
      session._failOpen(error);
      return false;
    }
  }

  void _adopt(ThreadSession next) {
    if (!identical(thread, next) && (!thread.draft || thread.starting.value)) {
      thread.leave();
    }
    if (next.draft) {
      next._left = false;
      _lastDraft = next;
    }
    _current = next;
    open.value = next.key;
    current.value = next;
    _syncDraftKey();
    _showPending();
    _updateSessionProblem();
  }

  Future<bool> openListed(HostThread listed, {bool renameOnAttach = false}) =>
      openThread(
        listed.thread.id,
        address: listed.address,
        root: listed.root,
        renameOnAttach: renameOnAttach,
      );

  bool isOpenThread(HostThread listed) {
    final key = open.value;
    return key.thread == listed.thread.id &&
        key.environment == environmentOf(listed.address);
  }

  bool isNoProject(HostThread listed) => isNoProjectRoot(listed.root);

  bool isNoProjectRoot(String root) =>
      (folders?.holds(root) ?? false) || ThreadFolders.isNoProjectFolder(root);

  Future<void> openRelated(String id) async {
    final root = listedThread(id, thread.address)?.root ?? thread.root;
    if (root == null) {
      notify(NoticeLevel.error, '$openFailure: its folder is unknown.');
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
      session._failOpen('its folder is unknown.');
    } on Object catch (error) {
      session._failOpen(error);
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

  void draftFor(ThreadSession draft, BridgeCheckedOut checked) {
    draft.worktree.value = checked.worktree;
    draft.newWorktree.value = false;
  }
}
