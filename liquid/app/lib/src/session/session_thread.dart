part of 'session_state.dart';

typedef _Opened = ({
  BridgeSubscription subscribed,
  String title,
  bool builtIn,
  BridgeModelChoice? chosen,
  BridgePermissions? mode,
});

class ThreadSession {
  ThreadSession._(
    this._state,
    this.key,
    this.address,
    this.root, {
    this.draft = false,
  }) : diff = DiffState(hideWhitespace: _state.hideWhitespace),
       permissions = ValueNotifier(_state.defaultPermissionsFor(null));

  final SessionState _state;
  ThreadKey key;
  bool draft;
  bool startAttempted = false;
  int _issuePicks = 0;
  Future<bool>? _modelChange;
  BridgeModelChoice? _modelInEffect;
  bool newAgent = false;
  bool builtIn = false;
  bool renameOnAttach = false;
  final starting = ValueNotifier(false);
  final openFailed = ValueNotifier(false);
  String? address;
  String? root;

  final DiffState diff;
  final status = ValueNotifier(RunStatus.idle);
  final items = ValueNotifier<List<ItemView>>(const []);
  final readingChat = ValueNotifier(false);
  final request = ValueNotifier<BridgeRequest?>(null);
  final requests = ValueNotifier<List<BridgeRequest>>(const []);
  final secretRequest = ValueNotifier<BridgeRequest?>(null);
  final sessionTitle = ValueNotifier<String?>(null);
  final renaming = ValueNotifier<bool>(false);
  final sessionBuiltIn = ValueNotifier(false);
  final queued = ValueNotifier<List<BridgeTurn>>(const []);
  final savingQueued = ValueNotifier<Set<int>>(const {});
  final turns = ValueNotifier<List<BridgeTurn>>(const []);
  final statistics = ValueNotifier<BridgeStatistics?>(null);
  final statisticsProblem = ValueNotifier<({String title, String text})?>(null);
  final contextWindow = ValueNotifier<BridgeContext?>(null);
  final servers = ValueNotifier<List<BridgeLocalServer>>(const []);
  final repositories = ValueNotifier<List<BridgeRepository>>(const []);
  final projectScripts = ValueNotifier<List<BridgeProjectScript>>(const []);
  final automations = ValueNotifier<List<BridgeAutomation>>(const []);
  final lineage = ValueNotifier<BridgeLineage?>(null);
  final limits = ValueNotifier<BridgeUsageLimits?>(null);
  final hostName = ValueNotifier<String?>(null);
  final totals = ValueNotifier(const SessionTotals());
  final handoff = ValueNotifier<BridgeHandoff?>(null);
  final model = ValueNotifier<BridgeModelChoice?>(null);
  final ValueNotifier<BridgePermissions> permissions;
  String? startAddress;
  final startRoot = ValueNotifier<String?>(null);
  final base = ValueNotifier<String?>(null);
  final worktree = ValueNotifier<String?>(null);
  final newWorktree = ValueNotifier(true);
  final issue = ValueNotifier<StartIssue?>(null);
  final providers = ValueNotifier<List<BridgeProvider>>(const []);
  final favorites = ValueNotifier<List<BridgeModelFavorite>>(const []);
  final lastVisit = ValueNotifier<int?>(null);
  late final git = ValueNotifier<GitState>(_gitFor(const NoCheckout()));
  final changes = ValueNotifier<List<BridgeAgentChange>>(const []);
  final mentions = ValueNotifier<List<BridgeMention>>(const []);
  late final tools = ThreadTools(this);

  SessionBackend? _session;
  bool _left = false;
  bool _lost = false;
  StreamSubscription<BridgeEvent>? _subscription;
  final _follows = <StreamSubscription<dynamic>>[];
  Timer? _mentionPoll;
  final _byId = <int, ItemView>{};
  final _requestsById = <String, BridgeRequest>{};
  List<BridgeEvent>? _held;
  int _sequence = 0;
  int _applied = 0;
  int _confirmed = 0;
  bool _confirming = false;
  int _turnReads = 0;
  int _titleReads = 0;
  int _reloads = 0;

  SessionBackend? get session => _session;

  String? get startHostAddress => startRoot.value == null ? null : startAddress;

  bool hasStart(String? address, String? root) =>
      startAddress == address && startRoot.value == root;

  void leave() {
    _left = true;
    _release();
  }

  void _failOpen(Object error) {
    if (_left) return;
    openFailed.value = true;
    _state.notify(NoticeLevel.error, '$openFailure: $error');
  }

  void locate(String? address, String root) {
    this.address = address;
    this.root = root;
  }

  void _release() {
    _mentionPoll?.cancel();
    unawaited(_subscription?.cancel());
    _subscription = null;
    for (final follow in _follows) {
      unawaited(follow.cancel());
    }
    _follows.clear();
    _session?.close();
    _session = null;
    _setGit(const NoCheckout());
  }

  Future<_Opened?> _readOpened(SessionBackend next) async {
    try {
      return (
        subscribed: await next.subscribe(),
        title: await next.title(),
        builtIn: await next.builtIn(),
        chosen: await next.model(),
        mode: await next.permissions(),
      );
    } on Object catch (error) {
      next.close();
      _failOpen(error);
      return null;
    }
  }

  bool _activate(SessionBackend next, _Opened opened, HostBackend host) {
    _session = next;
    _lost = false;
    if (opened.mode case final mode?) permissions.value = mode;
    if (_state.agents.hostedOf(this) case final hosted?) {
      permissions.value = hosted.agent.permissions;
    }
    if (_state._pendingPermissions[key] case final pending?) {
      permissions.value = pending;
    }
    _state._updateSessionProblem();
    readingChat.value = true;
    lastVisit.value = _state.recent.value
        .where((listed) => listed.thread.id == next.id)
        .firstOrNull
        ?.thread
        .visitedMs;
    sessionTitle.value = opened.title;
    sessionBuiltIn.value = opened.builtIn;
    if (renameOnAttach) renaming.value = true;
    if (opened.chosen != null) model.value = opened.chosen;
    try {
      _setGit(next.git());
      _restore(opened.subscribed.snapshot);
      _subscription = next
          .events(opened.subscribed.id)
          .listen(
            _receive,
            onError: (Object error) {
              if (_left) return;
              _lost = true;
              _state.failHost(address, hostProblem(address, error));
            },
          );
    } on Object catch (error) {
      _release();
      _clear();
      _failOpen(error);
      return false;
    }
    unawaited(readStatistics());
    unawaited(readChanges());
    unawaited(_follow(next, host));
    unawaited(_readAgent());
    unawaited(tools.read());
    unawaited(next.visit().catchError((Object _) {}));
    return true;
  }

  Future<bool> attach(SessionBackend next, HostBackend host) async {
    if (_left) {
      next.close();
      return false;
    }
    final opened = await _readOpened(next);
    if (opened == null) return false;
    if (_left) {
      next.close();
      return false;
    }
    return _activate(next, opened, host);
  }

  Future<void> _readAgent() async {
    if (_state.agents.list.value.isEmpty) await _state.agents.load();
    if (_left) return;
    await readAgentChanges();
    await readAgentMentions();
  }

  HostBackend _agentHost(HostAgent hosted) =>
      _state.hostOf(hosted.address) ??
      (throw StateError('Liquid is not connected to the agent host.'));

  Future<void> readAgentChanges() async {
    final hosted = _state.agents.hostedOf(this);
    if (hosted == null) return;
    try {
      changes.value = await _agentHost(hosted).agentChanges(hosted.agent.id);
    } on Object catch (error) {
      _state.notify(NoticeLevel.warning, 'Could not read the agent: $error');
    }
  }

  Future<void> readAgentMentions() async {
    final id = session?.id;
    final host = _state.hostOf(address);
    if (id == null || host == null) return;
    try {
      final read = await host.agentMentions(id);
      if (_left) return;
      mentions.value = read;
      _mentionPoll?.cancel();
      if (read.any((mention) => !mention.answered)) {
        _mentionPoll = Timer(mentionPoll, () => unawaited(readAgentMentions()));
      }
    } on Object catch (_) {
      if (!_left && mentions.value.any((m) => !m.answered)) {
        _mentionPoll?.cancel();
        _mentionPoll = Timer(mentionPoll, () => unawaited(readAgentMentions()));
      }
    }
  }

  void _clear() {
    items.value = const [];
    requests.value = const [];
    request.value = null;
    secretRequest.value = null;
    queued.value = const [];
    turns.value = const [];
    status.value = RunStatus.idle;
  }

  Future<void> _follow(SessionBackend next, HostBackend host) async {
    await Future.wait([
      _watch(
        'the servers',
        next.servers,
        next.serverChanges,
        (value) => servers.value = value,
      ),
      _read(
        'the repositories',
        next.repositories,
        (value) => repositories.value = value,
      ),
      _read(
        'the project scripts',
        next.projectScripts,
        (value) => projectScripts.value = value,
      ),
      _watch(
        'the scheduled tasks',
        next.automations,
        next.automationChanges,
        (value) => automations.value = value,
      ),
      _watch(
        'the related threads',
        next.lineage,
        next.lineageChanges,
        (value) => lineage.value = value,
      ),
      _read('the models', host.providers, (value) => providers.value = value),
      _read(
        'the favorite models',
        host.favorites,
        (value) => favorites.value = value,
      ),
      _read('the host name', host.environmentName, (value) {
        hostName.value = value;
      }),
    ]);
  }

  Future<void> _watch<T>(
    String what,
    Future<T> Function() read,
    Stream<T> Function() changes,
    void Function(T value) set,
  ) => _read(what, read, (value) {
    set(value);
    _follows.add(
      changes().listen(
        set,
        onError: (Object error) {
          if (!_left) {
            _state.notify(
              NoticeLevel.warning,
              'Could not follow $what: $error',
            );
          }
        },
      ),
    );
  });

  Future<void> _read<T>(
    String what,
    Future<T> Function() read,
    void Function(T value) set,
  ) async {
    try {
      final value = await read();
      if (!_left) set(value);
    } on Object catch (error) {
      if (!_left) {
        _state.notify(NoticeLevel.warning, 'Could not read $what: $error');
      }
    }
  }

  void _setGit(GitBackend backend) {
    final previous = git.value;
    git.value = _gitFor(backend);
    previous.dispose();
  }

  GitState _gitFor(GitBackend backend) {
    final state = GitState(
      backend,
      onError: (title, message) =>
          _state.notify(NoticeLevel.error, '$title: $message'),
    );
    state.status.addListener(() {
      final scope = diff.scope.value;
      if (scope is UncommittedChanges || scope is BranchChanges) {
        unawaited(readChanges());
      }
    });
    return state;
  }
}
