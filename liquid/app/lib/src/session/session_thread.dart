part of 'session_state.dart';

enum _ProjectChoice() {
  chosen,
  saved,
  required,
}

typedef _StartProject = ({String? root, _ProjectChoice choice});

typedef _Opened = ({
  BridgeSubscription subscribed,
  String title,
  bool builtIn,
  BridgeModelChoice? chosen,
  BridgePermissions? mode,
});

class ThreadSession._(
  final SessionState _state,
  var ThreadKey key,
  var String? address,
  var String? root, {
  var HostBackend? host,
  var bool draft = false,
  final bool newAgent = false,
  final bool quiet = false,
}) {
  LinkedThread? linked;
  bool startAttempted = false;

  DraftKey get _draftKey =>
      newAgent && draft ? newAgentDraft : draftOfThread(key);
  int _issuePicks = 0;
  final _retryingSetup = <int>{};
  Future<bool>? _modelChange;
  BridgeModelChoice? _modelInEffect;
  bool builtIn = false;
  bool renameOnAttach = false;
  final starting = ValueNotifier(false);
  final preparing = ValueNotifier(false);
  final startingSideChat = ValueNotifier(false);
  final sending = ValueNotifier(0);
  final openFailed = ValueNotifier(false);
  late final diff = DiffState(
    comments: _state.composerDrafts.reviewsOf(_draftKey),
    hideWhitespace: _state.hideWhitespace,
  );
  late final intent = _state.composerDrafts.intentOf(_draftKey);
  final status = ValueNotifier(RunStatus.idle);
  final items = ValueNotifier(Joined<ItemView>(const []));
  final readingChat = ValueNotifier(false);
  final earlier = ValueNotifier(EarlierTurns.none);
  QuestionDraft answersFor(BridgeRequest request) =>
      _state.composerDrafts.answersFor(draftOfThread(key), request);

  final request = ValueNotifier<BridgeRequest?>(null);
  final requests = ValueNotifier<List<BridgeRequest>>(const []);
  final secretRequest = ValueNotifier<BridgeRequest?>(null);
  final sessionTitle = ValueNotifier<String?>(null);
  final renaming = ValueNotifier<bool>(false);
  final sessionBuiltIn = ValueNotifier(false);
  final queued = ValueNotifier<List<BridgeTurn>>(const []);
  final fileChanges = ValueNotifier<List<String>>([]);
  final turns = ValueNotifier<List<BridgeTurn>>(const []);
  (int, int?)? get lastFinished {
    for (final turn in turns.value.reversed) {
      if (turn.status == .completed || turn.status == .aborted) {
        return (turn.number, turn.endedMs);
      }
    }
    return null;
  }

  late final statistics = WatchedValue<BridgeStatistics?>(
    null,
    onWatched: () {
      unawaited(_statisticsRead.again());
    },
  );
  final contextWindow = ValueNotifier<ContextWindow?>(null);
  final servers = ValueNotifier<List<LocalServer>>(const []);
  final repositories = ValueNotifier<List<Repository>>(const []);
  final projectScripts = ValueNotifier<List<ProjectScript>>(const []);
  final automations = ValueNotifier<List<BridgeAutomation>>(const []);
  final lineage = ValueNotifier<Lineage?>(null);
  final limits = ValueNotifier<UsageLimits?>(null);
  final sourceLimits = ValueNotifier<List<BridgeProviderLimits>?>(null);
  final hostName = ValueNotifier<String?>(null);
  final totals = ValueNotifier(const SessionTotals());
  final handoff = ValueNotifier<BridgeHandoff?>(null);
  int _handoffReads = 0;
  final activity = ValueNotifier(idleActivity);
  final model = ValueNotifier<BridgeModelChoice?>(null);
  final models = ValueNotifier<List<BridgeModelChoice>?>(null);
  final fallback = ValueNotifier<ModelStandIn?>(null);
  var _modelPicked = false;
  var _startReads = 0;
  var _startShown = 0;

  BridgeModelChoice? get wantedModel => fallback.value?.wanted ?? model.value;

  void _startWith(BridgeModelChoice? choice) {
    models.value = null;
    model.value = choice;
    fallback.value = null;
    _modelPicked = false;
  }

  final restricted = ValueNotifier(false);

  Future<bool> _canContinue(SessionBackend session, {bool away = false}) async {
    final mode = await session.permissions();
    if (away && _left) return mode == .fullAccess;
    if (_left || !identical(session, _session)) return false;
    restricted.value = mode != .fullAccess;
    return !restricted.value;
  }

  Future<void> readAccess() async {
    final session = _session;
    if (session == null) return;
    try {
      await _canContinue(session);
    } on Object catch (_) {}
  }

  var _projectChoice = _ProjectChoice.chosen;

  _StartProject get _inheritedProject => (
    root: _projectChoice == .required ? null : startRoot.value,
    choice: _projectChoice,
  );

  Future<bool> _listedStart(HostBackend host, String root) async {
    final address = startAddress;
    final projects = await host.hostProjects();
    if (!draft ||
        _projectChoice != .saved ||
        startAddress != address ||
        startRoot.value != root ||
        !identical(host, viewHost)) {
      return false;
    }
    if (projects.any((project) => project.root == root)) return true;
    _projectChoice = .required;
    (_state.main ?? _state)._unsent?.changed();
    return false;
  }

  final startAt = ValueNotifier<String?>(null);
  String? get startAddress => startAt.value;
  set startAddress(String? address) => startAt.value = address;
  String? startEnvironment;
  final startRoot = ValueNotifier<String?>(null);
  final base = ValueNotifier<String?>(null);
  final worktree = ValueNotifier<String?>(null);
  final newWorktree = ValueNotifier(true);
  String? _usualBase;

  bool get _startsAsUsual =>
      worktree.value == null &&
      (base.value == null || base.value == _usualBase);
  final issue = ValueNotifier<StartIssue?>(null);
  final providers = ValueNotifier<List<BridgeProvider>>(const []);
  final favorites = ValueNotifier<List<BridgeModelFavorite>>(const []);
  final lastVisit = ValueNotifier<int?>(null);
  late final git = ValueNotifier<GitState>(_gitFor(.unanswered()));
  final changes = ValueNotifier<List<BridgeAgentChange>>(const []);
  final arrived = ValueNotifier<List<BridgeArrivedRoutine>>(const []);
  int _arrivedReads = 0;
  final mentions = ValueNotifier<List<BridgeMention>>(const []);
  late final tools = ThreadTools(this);
  final secretFields = <bool Function(String value)>[];

  SessionBackend? _session;
  bool _left = false;
  StreamSubscription<BridgeEvent>? _subscription;
  final _follows = <StreamSubscription<dynamic>>[];
  OwedRead? _automationsRead;
  StreamSubscription<List<BridgeAutomation>>? _automationsHeard;
  ForegroundTimer? _mentionPoll;
  final _byId = <int, ItemView>{};
  var _log = ChatLog();
  final _requestsById = <String, BridgeRequest>{};
  List<BridgeEvent>? _held;
  String? _cursor;
  @visibleForTesting
  String? get cursor => _cursor;
  int? _start;
  List<BridgeEvent>? _late;
  Completer<bool>? _page;
  var _paged = false;
  int _sequence = 0;
  late final _confirmations = Confirmations(
    (applied) => _left ? null : _session?.confirmApplied(applied),
  );
  bool _changesOwed = false;
  late final _statisticsRead = OwedRead(_readStatistics, owed: true);
  late final _usageRead = OwedRead(_readUsage);
  late final _turnEndRead = OwedRead(_readTurnEnd);
  late final _reload = OwedRead(_readSnapshot);
  int _titleReads = 0;

  SessionBackend? get session => _session;

  bool get readOnly => linked != null;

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

  String? get viewAddress => draft ? startHostAddress : address;

  HostBackend? get viewHost => _state.hostOf(viewAddress, environment);

  void leave() {
    _left = true;
    _release();
  }

  void _failOpen(Object error) {
    if (_left) return;
    openFailed.value = true;
    if (!quiet) _state.notify(.error, '$openFailure: $error');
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
    _handoffReads++;
    _mentionPoll?.cancel();
    unawaited(_subscription?.cancel());
    _subscription = null;
    _automationsHeard = null;
    for (final follow in _follows) {
      unawaited(follow.cancel());
    }
    _follows.clear();
    _setGit(.unanswered());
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
    restricted.value = opened.mode != .fullAccess;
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
      void lost(Object error) {
        if (!_left && identical(_session, next)) {
          _state.failHost(address, hostProblem(address, error));
        }
      }

      _subscription = next
          .events(opened.subscribed.id)
          .listen(
            _receive,
            onError: lost,
            onDone: () => lost('The chat connection closed unexpectedly.'),
            cancelOnError: true,
          );
    } on Object catch (error) {
      _end(error);
      return false;
    }
    if (quiet) return true;
    unawaited(readUsage());
    _refreshChanges();
    unawaited(_follow(next));
    unawaited(_readAgent());
    unawaited(tools.read());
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
    await readArrivedRoutines();
    await readAgentMentions();
  }

  Future<void> readAgentChanges() async {
    final agent = _state.agents.reviewedIn(this);
    if (agent == null) return;
    try {
      changes.value = await agent.host.agentChanges(agent.id);
    } on Object catch (error) {
      _state.notify(.warning, 'Could not read the agent: $error');
    }
  }

  bool get answered => viewHost != null;

  Future<void> readArrivedRoutines() async {
    if (!answered) return;
    final read = ++_arrivedReads;
    final hosted = _state.agents.hostedOf(this);
    if (hosted == null || hosted.agent.thread != key.thread) {
      arrived.value = const [];
      return;
    }
    bool current() => !_left && read == _arrivedReads && answered;
    try {
      final now = await hosted.host.agentArrivedRoutines(hosted.agent.id);
      if (current()) arrived.value = now;
    } on Object catch (_) {
      if (current()) {
        _state.notify(
          .warning,
          'Could not read the Automations that came with the move.',
        );
      }
    }
  }

  Future<void> readAgentMentions() async {
    final id = session?.id;
    final host = this.host;
    if (id == null || host == null || !_state.answers(address)) return;
    try {
      final read = await host.agentMentions(id);
      if (_left) return;
      mentions.value = read;
    } on Object catch (_) {
      if (_left) return;
    }
    _mentionPoll?.cancel();
    if (mentions.value.any((mention) => !mention.answered)) {
      _mentionPoll = ForegroundTimer(mentionPoll, readAgentMentions);
    }
  }

  void _clear() {
    items.value = Joined(const []);
    _startsAt(null, null);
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
      (_automationsRead = OwedRead(() => _followAutomations(next)))(),
      _watch('the related threads', next.lineage, next.lineageChanges, lineage),
      _fill('the models', host.providers, providers),
      _fill('the favorite models', host.favorites, favorites),
      _fill('the host name', host.environmentName, hostName),
    ]);
  }

  Future<void> readAutomations() async => _automationsRead?.call();

  Future<bool> _followAutomations(SessionBackend next) async {
    if (!identical(viewHost, host)) return false;
    final read = Completer<bool>();
    late final StreamSubscription<List<BridgeAutomation>> heard;
    try {
      heard = next.automations().listen(
        (value) {
          automations.value = value;
          if (read.isCompleted) return;
          _follows.remove(_automationsHeard);
          unawaited(_automationsHeard?.cancel());
          _automationsHeard = heard;
          read.complete(true);
        },
        onError: (Object error) => _warn(
          'Could not ${read.isCompleted ? 'follow' : 'read'} '
          'the Automations: $error',
        ),
        onDone: () {
          _follows.remove(heard);
          if (!read.isCompleted) read.complete(false);
        },
      );
    } on Object catch (error) {
      _warn('Could not read the Automations: $error');
      return false;
    }
    _follows.add(heard);
    return read.future;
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
    if (!_left && !quiet) _state.notify(.warning, text);
  }

  Future<bool> _fill<T>(
    String what,
    Future<T> Function() read,
    ValueNotifier<T> into,
  ) => _read(what, read, (value) => into.value = value);

  Future<bool> _read<T>(
    String what,
    Future<T> Function() read,
    void Function(T value) set,
  ) async {
    try {
      final value = await read();
      if (!_left) set(value);
      return true;
    } on Object catch (error) {
      _warn('Could not read $what: $error');
      return false;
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
      online: () => _state.answers(viewAddress),
      onError: (title, message) {
        final name = sessionTitle.value ?? listed?.thread.title ?? key.thread;
        _state.notify(.error, '$title in “$name”: $message');
      },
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
