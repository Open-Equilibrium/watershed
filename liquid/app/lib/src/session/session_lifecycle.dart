part of 'session_state.dart';

typedef StartBranch = ({String? branch, String? worktree});

extension SessionLifecycle on SessionState {
  ThreadSession _newDraft({
    required String? address,
    required String? environment,
    required _StartProject project,
    String? base,
    bool newWorktree = true,
    bool newAgent = false,
    ThreadKey? key,
  }) {
    final next = ThreadSession._(
      this,
      key ??
          (
            environment: project.root == null ? null : environment,
            thread: newThreadId(),
          ),
      null,
      null,
      draft: true,
      newAgent: newAgent,
    );
    next.startAddress = address;
    next.startEnvironment = environment;
    next._projectChoice = project.choice;
    next.startRoot.value = project.root;
    next.base.value = next._usualBase = base;
    next.newWorktree.value = newWorktree;
    if ((main ?? this)._unsent case final unsent?) {
      for (final setting in <Listenable>[
        next.startRoot,
        next.base,
        next.newWorktree,
        next.worktree,
        next.model,
        next.models,
        next.fallback,
        next.tools,
      ]) {
        setting.addListener(unsent.changed);
      }
    }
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
    final _StartProject project = start == null
        ? source._inheritedProject
        : (
            root: chosen == null || isNoProjectRoot(chosen) ? null : chosen,
            choice: .chosen,
          );
    final address = start == null
        ? source.startAddress
        : chosen != null && project.root == null
        ? null
        : start.address;
    final home = project.root == null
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
            project,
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
        newAgent: agent,
        address: address,
        environment: home,
        project: project,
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
    _StartProject project, {
    required bool agent,
    required bool builtIn,
    StartBranch? on,
  }) {
    if (agent) {
      final saved = _drafts.where((draft) => draft.newAgent).lastOrNull;
      if (saved == null || saved.starting.value || saved.preparing.value) {
        return null;
      }
      final same = saved.hasStart(address, environment, project.root);
      if (same && project.choice == .chosen && saved._projectChoice == .saved) {
        saved._projectChoice = .chosen;
      }
      return same || composerDrafts.holds(newAgentDraft) ? saved : null;
    }
    final matching = [
      for (final draft in _drafts)
        if (!draft.starting.value &&
            !draft.preparing.value &&
            !draft.newAgent &&
            draft.builtIn == builtIn &&
            (project.choice == .chosen ||
                draft._projectChoice == project.choice) &&
            draft.hasStart(address, environment, project.root) &&
            _matches(draft, on))
          draft,
    ];
    return matching
            .where((draft) => composerDrafts.holds(draftOfThread(draft.key)))
            .firstOrNull ??
        matching.firstOrNull;
  }

  bool hasBlockDraft(BlockPlace at) => _blockDrafts.containsKey(at);

  void openBlockDraft(BlockPlace at) {
    block = at;
    final saved = main!._blockDrafts.remove(at);
    openDraft(saved == null ? thread : _restoreStart(saved.key, saved.start));
  }

  Map<DraftKey, ({BlockPlace? at, SavedDraft start})> _starts(
    Set<DraftKey> keys,
  ) => {
    for (final draft in _drafts)
      if (draft._draftKey case final key when keys.contains(key))
        key: (at: null, start: _startOf(draft)),
    for (final entry in _blockDrafts.entries)
      draftOfThread(entry.value.key): (at: entry.key, start: entry.value.start),
    for (final beside in _beside)
      if (beside.block case final at? when beside.thread.draft)
        draftOfThread(beside.thread.key): (
          at: at,
          start: _startOf(beside.thread),
        ),
  };

  void forgetEnvironment(String environment) {
    final keys = composerDrafts.unsent.keys.toSet();
    final starts = _starts(keys);
    for (final key in keys) {
      if (key.environment == environment && !starts.containsKey(key)) {
        composerDrafts.drop(key);
      }
    }
  }

  List<SavedDraft> _unsentEntries() {
    final unsent = composerDrafts.unsent;
    for (final state in together) {
      final shown = state.thread;
      if (shown.draft) continue;
      final message = unsent[draftOfThread(shown.key)];
      if (message != null && message.text.trimLeft().startsWith('@')) {
        shown._planRoute(message, message.quote ?? message.text.trim());
      }
    }
    for (final draft in _drafts) {
      final current = unsent[draftOfThread(draft.key)];
      if (current != null && !current.empty) draft._reserve(current);
    }
    final starts = _starts(unsent.keys.toSet());
    return [
      for (final MapEntry(:key, value: content) in unsent.entries)
        if (starts[key] case final draft
            when draft != null || key.newAgent || key.environment != null)
          {
            'environment': key.environment,
            'thread': key.thread,
            'newAgent': key.newAgent,
            ...content.toJson(),
            if (composerDrafts.revisions(key) case final edits
                when edits.isNotEmpty)
              'edits': edits.toList(),
            if (composerDrafts.pending(key) case final pending
                when pending.isNotEmpty)
              'pending': [for (final message in pending) message.toJson()],
            if (draft?.at case final at?)
              'block': {'page': at.page, 'id': at.block},
            'start': ?draft?.start,
          },
    ];
  }

  SavedDraft _startOf(ThreadSession start) => {
    if (start._projectChoice == .required) 'choose': true,
    'address': start.startAddress,
    'environment': start.startEnvironment,
    'root': start.startRoot.value,
    if (start.wantedModel case final model?) 'model': modelChoiceJson(model),
    if (start._modelPicked) 'picked': true,
    if (start.models.value case final models?)
      'models': models.map(modelChoiceJson).toList(),
    'worktree': start.worktree.value,
    'base': start.base.value,
    'usual': start._startsAsUsual,
    'newWorktree': start.newWorktree.value,
    'builtIn': start.builtIn,
    'tools': start.tools._save(),
  };

  void _restoreUnsent(List<SavedDraft> saved) {
    for (final entry in saved) {
      var key = (
        environment: entry['environment'] as String?,
        thread: entry['thread'] as String?,
        newAgent: entry['newAgent'] == true,
      );
      final start = entry['start'];
      if (key.newAgent && start is SavedDraft) {
        if (!_drafts.any((draft) => draft.newAgent)) {
          _restoreStart(null, start);
        }
      } else if (key.thread case final thread?) {
        final id = (environment: key.environment, thread: thread);
        if (entry['block'] case {'page': String page, 'id': String block}) {
          final at = (page: page, block: block);
          final live = _beside
              .where(
                (s) =>
                    s.block == at && s.thread.draft && !s.composerDrafts.idle,
              )
              .firstOrNull;
          if (live != null) {
            live.thread._projectChoice = .required;
            key = draftOfThread(live.thread.key);
          } else if (_blockDrafts[at] case final previous?) {
            previous.start['choose'] = true;
            key = draftOfThread(previous.key);
          } else {
            _blockDrafts[at] = (
              key: id,
              start: start is SavedDraft ? start : {},
            );
          }
        } else if (entry.containsKey('start')) {
          _restoreStart(id, start is SavedDraft ? start : {});
        }
      }
      final current = OutgoingMessage.restore(key, entry);
      if (!current.empty) composerDrafts.restoreUnsent(current);
      for (final item
          in (entry['pending'] as List?)?.whereType<SavedDraft>() ??
              const <SavedDraft>[]) {
        composerDrafts.restoreUnsent(OutgoingMessage.restore(key, item));
      }
      if (entry['edits'] case final List edits) {
        composerDrafts.restoreRevisions(key, edits);
        for (final view in together) {
          final shown = view.thread;
          if (shown.session != null && draftOfThread(shown.key) == key) {
            composerDrafts.queuedTurns(
              key,
              shown.queued.value.map((t) => t.number),
            );
            break;
          }
        }
      }
    }
    if (_blockDrafts.isNotEmpty) blocksRestored.value = true;
  }

  ThreadSession _restoreStart(ThreadKey? key, Map<String, Object?> start) {
    final home = key?.environment;
    if (start
        case {
          'address': String? address,
          'environment': String? environment,
          'root': String? root,
          'base': String? base,
          'worktree': String? worktree,
          'newWorktree': bool newWorktree,
        }
        when (home == null || home == environment) &&
            (root == null ? home == null : environment != null)) {
      final draft = _newDraft(
        address: address,
        environment: home ?? environment,
        project: (
          root: root,
          choice: start['choose'] == true
              ? .required
              : root == null
              ? .chosen
              : .saved,
        ),
        base: base,
        newWorktree: newWorktree,
        key: key,
        newAgent: key == null,
      );
      draft.tools._restorePick(start['tools']);
      draft
        .._modelPicked = start['picked'] == true
        ..model.value = readModelChoice(start['model'])
        ..worktree.value = worktree
        ..builtIn = start['builtIn'] == true
        ..startAttempted = key != null;
      if (start['models'] case final List<Object?> models) {
        final choices = models.map(readModelChoice).nonNulls.toList();
        if (choices.isNotEmpty) draft.chooseModels(choices);
      }
      if (start['usual'] != true) draft._usualBase = null;
      return draft;
    }
    return _newDraft(
      address: null,
      environment: home,
      project: (root: null, choice: .required),
      key: key,
      newAgent: key == null,
    )..tools._restorePick(null);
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
    composerDrafts.moveTo(next._draftKey);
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
