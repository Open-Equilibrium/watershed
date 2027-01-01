part of 'session_state.dart';

typedef StartBranch = ({String? branch, String? worktree});

extension SessionLifecycle on SessionState {
  ThreadSession _newDraft({
    required String? address,
    required String? environment,
    required String? root,
    String? base,
    bool newWorktree = true,
    ThreadKey? key,
  }) {
    final next = ThreadSession._(
      this,
      key ??
          (
            environment: root == null ? null : environment,
            thread: newThreadId(),
          ),
      null,
      null,
      draft: true,
    );
    next.startAddress = address;
    next.startEnvironment = environment;
    next.startRoot.value = root;
    next.base.value = next._usualBase = base;
    next.newWorktree.value = newWorktree;
    _drafts.add(next);
    return next;
  }

  List<UnsentDraft> get unsentDrafts => [
    for (final draft in _drafts.reversed)
      if (!draft.newAgent && !draft.starting.value)
        if (composerDrafts.previewOf(draftOfThread(draft.key))
            case final preview?)
          if (_scoped(draft)) (draft: draft, preview: preview),
  ];

  bool _scoped(ThreadSession draft) {
    final root = draft.startRoot.value;
    return root == null
        ? sidebar.value.projects.isEmpty
        : sidebar.value.shows((address: draft.startAddress, root: root));
  }

  void discardDraft(ThreadSession draft) {
    final content = composerDrafts.take(draftOfThread(draft.key));
    threadUndo.offer(
      .discard,
      draft,
      () async =>
          _drafts.contains(draft) &&
              composerDrafts.restore(draftOfThread(draft.key), content)
          ? null
          : 'The draft has new content.',
      kept: content.files.clear,
    );
  }

  void markStarted(ThreadSession started) {
    started.draft = false;
    _drafts.remove(started);
  }

  void rekeyDraft(ThreadSession draft, String? environment, {String? thread}) {
    final from = draft.key;
    draft.key = (environment: environment, thread: thread ?? from.thread);
    if (draft.key == from) return;
    composerDrafts.rekey(draftOfThread(from), draftOfThread(draft.key));
    _moveKept(from, draft.key);
    open.value = this.thread.key;
  }

  ThreadSession newSession({
    bool builtIn = false,
    bool agent = false,
    ({String? address, String? root})? start,
    String? environment,
    ThreadSession? from,
    StartBranch? on,
    bool fresh = false,
  }) {
    if (main case final main?) {
      main.showThread?.call();
      return main.newSession(
        builtIn: builtIn,
        agent: agent,
        start: start,
        environment: environment,
        from: from ?? thread,
        on: on,
        fresh: fresh,
      );
    }
    agents.composing.value = false;
    final previous = from ?? thread;
    final source = previous.draft ? previous : _startDraft;
    final chosen = start?.root;
    final root = start == null
        ? source.startRoot.value
        : chosen == null || isNoProjectRoot(chosen)
        ? null
        : chosen;
    final address = start == null ? source.startAddress : start.address;
    final home = root == null
        ? environmentOf(null)
        : environment ??
              (start == null
                  ? source.startEnvironment
                  : environmentOf(address));
    final unsent = fresh
        ? null
        : _unsentDraft(
            address,
            home,
            root,
            agent: agent,
            builtIn: builtIn,
            on: on,
          );
    if (unsent != null) {
      _adopt(unsent);
    } else {
      final left = !previous.draft;
      final carried = previous.wantedModel;
      final next = _newDraft(
        address: address,
        environment: home,
        root: root,
        base: start == null && source._startsAsUsual ? source.base.value : null,
        newWorktree: !source._startsAsUsual || source.newWorktree.value,
      );
      if (on != null) _startOn(next, on);
      next.builtIn = builtIn;
      _adopt(next);
      final before = left ? previous.address : source.startHostAddress;
      if (before != next.startHostAddress) {
        next._startWith(null);
      } else if (_offeredDefault(source.providers.value) case final choice?) {
        next._startWith(choice);
      } else {
        next._startWith(carried);
      }
    }
    _showStartCheckout();
    unawaited(loadStart());
    return thread;
  }

  void openDraft(ThreadSession draft) {
    if (!_drafts.contains(draft)) return;
    agents.composing.value = false;
    _adopt(draft);
    _showStartCheckout();
    unawaited(loadStart());
  }

  void newThreadOnBranch(HostThread listed) {
    newSession(
      start: (address: listed.address, root: listed.root),
      on: (branch: listed.thread.branch, worktree: listed.thread.worktree),
    );
  }

  void _startOn(ThreadSession draft, StartBranch at) {
    draft.worktree.value = at.worktree;
    draft.newWorktree.value = false;
    draft.base.value = at.branch;
  }

  bool _matches(ThreadSession draft, StartBranch? on) => on == null
      ? draft._startsAsUsual
      : !draft.newWorktree.value &&
            draft.worktree.value == on.worktree &&
            draft.base.value == on.branch;

  ThreadSession? _unsentDraft(
    String? address,
    String? environment,
    String? root, {
    required bool agent,
    required bool builtIn,
    StartBranch? on,
  }) {
    final matching = [
      for (final draft in _drafts)
        if (!draft.starting.value &&
            !draft.preparing.value &&
            (agent || !draft.newAgent) &&
            draft.builtIn == builtIn &&
            draft.hasStart(address, environment, root) &&
            _matches(draft, on))
          draft,
    ];
    return matching
            .where((draft) => composerDrafts.holds(draftOfThread(draft.key)))
            .firstOrNull ??
        matching.firstOrNull;
  }

  Map<BlockPlace, DraftKey> get unsentBlocks => {
    ...blockDrafts,
    for (final beside in _beside)
      if (beside.block case final at? when beside.thread.draft)
        at: draftOfThread(beside.thread.key),
  };

  void forgetBlock(BlockPlace at, DraftKey key) {
    if (unsentBlocks[at] != key ||
        _beside.any((s) => s.block == at && s.thread.starting.value)) {
      return;
    }
    blockDrafts.remove(at);
    composerDrafts.drop(key);
  }

  void forgetEnvironment(String environment) {
    final local = {
      for (final draft in _drafts) draftOfThread(draft.key),
      ...unsentBlocks.values,
    };
    for (final key in composerDrafts.unsent.keys) {
      if (key.environment == environment && !local.contains(key)) {
        composerDrafts.drop(key);
      }
    }
  }

  List<SavedDraft> _unsentEntries() {
    final starts = {
      for (final draft in _drafts)
        if (!draft.newAgent) draftOfThread(draft.key): draft,
    };
    final blocks = {
      for (final MapEntry(key: at, value: key) in unsentBlocks.entries) key: at,
    };
    final unsent = composerDrafts.unsent;
    return [
      for (final key in {...starts.keys, ...unsent.keys})
        if ((unsent[key], starts[key], blocks[key])
            case (final content?, final start, final at)
            when start != null ||
                at != null ||
                key.newAgent ||
                key.environment != null)
          {
            'environment': key.environment,
            'thread': key.thread,
            'newAgent': key.newAgent,
            'text': content.text,
            if (composerDrafts.unconfirmed[key]
                case (:final id, content: [final text])
                when text == content.text.trim())
              'retry': id,
            'files': content.files,
            if (at != null) 'block': {'page': at.page, 'id': at.block},
            if (start != null)
              'start': {
                'address': start.startAddress,
                'environment': start.startEnvironment,
                'root': start.startRoot.value,
                'worktree': start.worktree.value,
                'base': start.base.value,
                'usual': start._startsAsUsual,
                'newWorktree': start.newWorktree.value,
                'builtIn': start.builtIn,
                'attempted': start.startAttempted,
              },
          },
    ];
  }

  void _restoreUnsent(List<SavedDraft> saved) {
    for (final entry in saved) {
      var key = (
        environment: entry['environment'] as String?,
        thread: entry['thread'] as String?,
        newAgent: entry['newAgent'] == true,
      );
      if ((key.thread, entry['start']) case (
        final thread?,
        final Map<String, Object?> start,
      )) {
        _restoreStart((environment: key.environment, thread: thread), start);
      }
      if (entry['block'] case {
        'page': final String page,
        'id': final String block,
      }) {
        final at = (page: page, block: block);
        final shown = _beside
            .where((beside) => beside.block == at && beside.thread.draft)
            .firstOrNull;
        if (shown == null) {
          blockDrafts[at] = key;
        } else {
          key = draftOfThread(shown.thread.key);
        }
      }
      final text = entry['text'] as String? ?? '';
      if (entry['retry'] case final String id) {
        composerDrafts.unconfirmed[key] = (content: [text.trim()], id: id);
      }
      composerDrafts.restoreUnsent(key, text, [
        ...?(entry['files'] as List<Object?>?)?.whereType<String>(),
      ]);
    }
  }

  void _restoreStart(ThreadKey key, Map<String, Object?> start) {
    final base = start['base'] as String?;
    final draft = _newDraft(
      address: start['address'] as String?,
      environment: start['environment'] as String?,
      root: start['root'] as String?,
      base: base,
      newWorktree: start['newWorktree'] == true,
      key: key,
    );
    draft
      ..worktree.value = start['worktree'] as String?
      ..builtIn = start['builtIn'] == true
      ..startAttempted = start['attempted'] == true;
    if (start['usual'] != true) draft._usualBase = null;
  }

  bool showDraft(ThreadKey key) {
    final draft = _drafts.where((draft) => draft.key == key).firstOrNull;
    if (draft == null) return false;
    agents.composing.value = false;
    _adopt(draft);
    if (!draft.starting.value) {
      _showStartCheckout();
      unawaited(loadStart());
    }
    return true;
  }

  Future<bool> openThread(
    String id, {
    String? address,
    required String root,
    String draft = '',
    bool renameOnAttach = false,
    HostBackend? host,
    bool inMain = false,
  }) async {
    if (main case final main?) {
      main.showThread?.call();
      if (main.thread.session != null &&
          main.open.value.thread == id &&
          identical(main.thread.host, host)) {
        return true;
      }
      return main.openThread(
        id,
        address: address,
        root: root,
        draft: draft,
        renameOnAttach: renameOnAttach,
        host: host,
        inMain: inMain,
      );
    }
    agents.composing.value = false;
    final ThreadKey key;
    final HostBackend on;
    try {
      final answering = _connected(address);
      on = host ?? answering;
      key = _keyOn(on, id);
    } on Object catch (error) {
      notify(.error, '$openFailure: $error');
      return false;
    }
    if (!inMain && _openBeside(_listedAt(key))) {
      if (draft.isNotEmpty) composerDrafts.merge(draftOfThread(key), draft);
      return true;
    }
    final session = _select(key, on, address: address, root: root);
    session.renameOnAttach = renameOnAttach;
    if (draft.isNotEmpty) {
      composerDrafts.merge(draftOfThread(session.key), draft);
    }
    return _load(session);
  }

  ThreadKey _keyOn(HostBackend host, String thread) => (
    environment:
        _agents.environmentAt(host) ??
        (throw StateError('This agent host connection has ended.')),
    thread: thread,
  );

  ThreadSession _select(
    ThreadKey key,
    HostBackend host, {
    String? address,
    String? root,
  }) {
    final session = ThreadSession._(this, key, address, root, host: host);
    _adopt(session);
    return session;
  }

  Future<bool> _load(ThreadSession session) async {
    try {
      return await session.attach(
        await session.host!.open(session.root!, session.key.thread),
      );
    } on Object catch (error) {
      session._failOpen(error);
      return false;
    }
  }

  ThreadSession watch(HostThread listed) {
    final HostThread(:host, :address, :root, :key) = listed;
    final session = ThreadSession._(
      this,
      key,
      address,
      root,
      host: host,
      quiet: true,
    );
    unawaited(
      host
          .open(root, key.thread)
          .then<void>(session.attach)
          .onError((error, _) => session._failOpen(error!)),
    );
    return session;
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
    _updateSessionProblem();
  }

  Future<bool> openListed(
    HostThread listed, {
    bool renameOnAttach = false,
    bool inMain = false,
  }) => openThread(
    listed.thread.id,
    host: listed.host,
    address: listed.address,
    root: listed.root,
    renameOnAttach: renameOnAttach,
    inMain: inMain,
  );

  bool isOpenThread(HostThread listed) {
    final key = open.value;
    return key.thread == listed.thread.id &&
        key.environment == listed.environment;
  }

  ThreadKey keyOf(HostThread listed) => _keyOn(listed.host, listed.thread.id);

  void findInThread(HostThread listed, String text, FoundNear? near) =>
      findAsked.value = (thread: listed.key, text: text, near: near);

  bool isNoProject(HostThread listed) => isNoProjectRoot(listed.root);

  bool isNoProjectRoot(String root) =>
      (folders?.holds(root) ?? false) || ThreadFolders.isNoProjectFolder(root);

  Future<bool> place(HostThread listed) => _load(
    _select(
      _keyOn(listed.host, listed.thread.id),
      listed.host,
      address: listed.address,
      root: listed.root,
    ),
  );

  Future<void> openSource(String id, {required String environment}) async {
    if (main case final main?) {
      main.showThread?.call();
      return main.openSource(id, environment: environment);
    }
    final current = thread;
    if (current.key.thread == id && current.key.environment == environment) {
      return;
    }
    if (_openBeside(_listedAt((environment: environment, thread: id)))) return;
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
        final host = _agents.at(address, environment);
        if (host == null) continue;
        final listed = await _listedThread(host, id);
        if (session._left) return;
        if (listed == null) continue;
        session.locate(host, address, listed.root);
        await session.attach(await host.open(listed.root, id));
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
    _startOn(draft, (branch: checked.branch, worktree: checked.worktree));
  }
}
