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
    this.host,
    this.draft = false,
  }) : permissions = ValueNotifier(_state.defaultPermissionsFor(null));

  final SessionState _state;
  ThreadKey key;
  bool draft;
  bool startAttempted = false;
  int _issuePicks = 0;
  final _retryingSetup = <int>{};
  Future<bool>? _modelChange;
  BridgeModelChoice? _modelInEffect;
  bool newAgent = false;
  bool builtIn = false;
  bool renameOnAttach = false;
  final starting = ValueNotifier(false);
  final startingSideChat = ValueNotifier(false);
  final sending = ValueNotifier(0);
  final openFailed = ValueNotifier(false);
  HostBackend? host;
  String? address;
  String? root;

  late final diff = DiffState(
    comments: _state.composerDrafts.reviewsOf(draftOfThread(key)),
    hideWhitespace: _state.hideWhitespace,
  );
  late final intent = _state.composerDrafts.intentOf(draftOfThread(key));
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
  late final statistics = WatchedValue<BridgeStatistics?>(
    null,
    onWatched: () {
      if (_statisticsStale) unawaited(_statisticsRead());
    },
  );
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
  final activity = ValueNotifier(idleActivity);
  final model = ValueNotifier<BridgeModelChoice?>(null);
  final models = ValueNotifier<List<BridgeModelChoice>?>(null);
  final _tried = <(String, String), _Tried>{};
  final fallback = ValueNotifier<ModelStandIn?>(null);
  var _modelPicked = false;

  BridgeModelChoice? get wantedModel => fallback.value?.wanted ?? model.value;

  void _startWith(BridgeModelChoice? choice) {
    models.value = null;
    model.value = choice;
    fallback.value = null;
    _modelPicked = false;
  }

  final ValueNotifier<BridgePermissions> permissions;
  String? startAddress;
  String? startEnvironment;
  final startRoot = ValueNotifier<String?>(null);
  final base = ValueNotifier<String?>(null);
  final worktree = ValueNotifier<String?>(null);
  final newWorktree = ValueNotifier(true);
  final issue = ValueNotifier<StartIssue?>(null);
  final providers = ValueNotifier<List<BridgeProvider>>(const []);
  final favorites = ValueNotifier<List<BridgeModelFavorite>>(const []);
  final lastVisit = ValueNotifier<int?>(null);
  late final git = ValueNotifier<GitState>(_gitFor(GitBackend.unanswered()));
  final changes = ValueNotifier<List<BridgeAgentChange>>(const []);
  final mentions = ValueNotifier<List<BridgeMention>>(const []);
  late final tools = ThreadTools(this);

  SessionBackend? _session;
  bool _left = false;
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
  bool _statisticsStale = true;
  late final _statisticsRead = OneAtATime(_readStatistics);
  late final _usageRead = OneAtATime(_readUsage);
  late final _turnEndRead = OneAtATime(_readTurnEnd);
  int _titleReads = 0;
  int _reloads = 0;

  SessionBackend? get session => _session;

  HostThread? get listed =>
      _session == null ? null : _state.listedThread(key.thread, host);

  String? get startHostAddress => startRoot.value == null ? null : startAddress;

  bool hasStart(String? address, String? environment, String? root) =>
      startAddress == address &&
      startRoot.value == root &&
      (startEnvironment == environment ||
          startEnvironment == null ||
          environment == null);

  String? get environment => draft ? startEnvironment : key.environment;

  HostBackend? get viewHost =>
      _state.hostOf(draft ? startHostAddress : address, environment);

  void leave() {
    _left = true;
    _release();
  }

  void _failOpen(Object error) {
    if (_left) return;
    openFailed.value = true;
    _state.notify(NoticeLevel.error, '$openFailure: $error');
  }

  void _end(Object error) {
    _release();
    _clear();
    _failOpen(error);
  }

  void locate(HostBackend host, String? address, String root) {
    this.host = host;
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
    _setGit(GitBackend.unanswered());
    _session?.close();
    _session = null;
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

  bool _activate(SessionBackend next, _Opened opened) {
    _session = next;
    permissions.value = _startingPermissions(opened.mode);
    _state._updateSessionProblem();
    readingChat.value = true;
    lastVisit.value = listed?.thread.visitedMs;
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
              _state.failHost(address, hostProblem(address, error));
            },
          );
    } on Object catch (error) {
      _end(error);
      return false;
    }
    unawaited(readUsage());
    _refreshChanges();
    unawaited(_follow(next));
    unawaited(_readAgent());
    unawaited(tools.read());
    unawaited(next.visit().catchError((Object _) {}));
    return true;
  }

  Future<bool> attach(SessionBackend next) async {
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
    return _activate(next, opened);
  }

  Future<void> _readAgent() async {
    if (_state.agents.list.value.isEmpty) await _state.agents.load();
    if (_left) return;
    await readAgentChanges();
    await readAgentMentions();
  }

  Future<void> readAgentChanges() async {
    final hosted = _state.agents.hostedOf(this);
    if (hosted == null) return;
    try {
      changes.value = await hosted.host.agentChanges(hosted.agent.id);
    } on Object catch (error) {
      _state.notify(NoticeLevel.warning, 'Could not read the agent: $error');
    }
  }

  Future<void> readAgentMentions() async {
    final id = session?.id;
    final host = this.host;
    if (id == null || host == null) return;
    try {
      final read = await host.agentMentions(id);
      if (_left) return;
      mentions.value = read;
    } on Object catch (_) {
      if (_left) return;
    }
    _mentionPoll?.cancel();
    if (mentions.value.any((mention) => !mention.answered)) {
      _mentionPoll = Timer(mentionPoll, () => unawaited(readAgentMentions()));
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

  Future<void> _follow(SessionBackend next) async {
    final host = this.host!;
    await Future.wait([
      _watch('the servers', next.servers, next.serverChanges, servers),
      _fill('the repositories', next.repositories, repositories),
      _fill('the project scripts', next.projectScripts, projectScripts),
      _watch(
        'the scheduled tasks',
        next.automations,
        next.automationChanges,
        automations,
      ),
      _watch('the related threads', next.lineage, next.lineageChanges, lineage),
      _fill('the models', host.providers, providers),
      _fill('the favorite models', host.favorites, favorites),
      _fill('the host name', host.environmentName, hostName),
    ]);
  }

  Future<void> _watch<T>(
    String what,
    Future<T> Function() read,
    Stream<T> Function() changes,
    ValueNotifier<T> into,
  ) => _read(what, read, (value) {
    into.value = value;
    _follows.add(
      changes().listen(
        (next) => into.value = next,
        onError: (Object error) => _warn('Could not follow $what: $error'),
      ),
    );
  });

  void _warn(String text) {
    if (!_left) _state.notify(NoticeLevel.warning, text);
  }

  Future<void> _fill<T>(
    String what,
    Future<T> Function() read,
    ValueNotifier<T> into,
  ) => _read(what, read, (value) => into.value = value);

  Future<void> _read<T>(
    String what,
    Future<T> Function() read,
    void Function(T value) set,
  ) async {
    try {
      final value = await read();
      if (!_left) set(value);
    } on Object catch (error) {
      _warn('Could not read $what: $error');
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
        _refreshChanges();
      }
    });
    return state;
  }
}
