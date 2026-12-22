import 'dart:async';

import 'package:flutter/foundation.dart';

import '../agent/thread_word.dart';
import '../rust/api/agents.dart';
import '../rust/api/automation.dart';
import '../rust/api/session.dart';
import '../rust/api/thread.dart';
import '../session/agents_state.dart';
import '../session/backend.dart';
import '../session/model_favorites.dart';
import '../session/projects.dart';
import '../session/session_state.dart';
import 'lookup.dart';
import 'same_content.dart';
import 'workspace_state.dart';

typedef AssignHost = ({String environment, String name, bool local});

typedef AssignProject = ({String root, String name});

typedef HostChoices = ({
  List<AssignProject> projects,
  List<BridgeProvider> providers,
  List<BridgeModelFavorite> favorites,
  BridgeModelChoice? model,
});

const canEditRole = '00000000000000000000000000000002';

const noModel = BridgeModelChoice(
  instance: '',
  model: '',
  optionIds: [],
  values: [],
  toggleIds: [],
);

const HostChoices noChoices = (
  projects: [],
  providers: [],
  favorites: [],
  model: null,
);

BridgeAssign assignNewThread(
  AssignHost? host,
  HostChoices choices,
  String? area,
  String task,
) {
  final project = choices.projects.firstOrNull;
  final local = host?.local ?? true;
  return BridgeAssign(
    host: host?.environment ?? '',
    hostName: host?.name ?? '',
    thread: BridgeNewThread(
      root: project?.root ?? '',
      project: project?.name ?? '',
      model: choices.model ?? noModel,
      permissions: BridgePermissions.supervised,
      role: local ? canEditRole : null,
      area: local ? area : null,
    ),
    task: task,
  );
}

class ManyRows {
  ManyRows(this.starts, this._assign);

  final List<BridgeStart> starts;
  final void Function(int count) _assign;

  void assign(int count) => _assign(count);
}

enum RowStage {
  starting,
  waiting,
  canceling,
  refused,
  queued,
  working,
  completed,
  stopped,
  offline,
  elsewhere,
  archived,
  deleted,
  unknown,
}

enum RowNews {
  nothing(''),
  approval('Pending Approval'),
  input('Awaiting Input'),
  refused('Didn’t start'),
  failed('Failed'),
  completed('Completed');

  const RowNews(this.word);

  final String word;
}

class RowWork {
  const RowWork(
    this.stage, {
    this.start,
    this.worker,
    this.listed,
    this.turn,
    this.ahead = 0,
  });

  final RowStage stage;
  final BridgeStart? start;
  final BridgeWorker? worker;
  final HostThread? listed;
  final BridgeTurn? turn;
  final int ahead;

  BridgeNamedAgent? get agent => worker?.agent ?? start?.to.agent;

  String get hostName => worker?.hostName ?? start!.to.hostName;

  bool get busy => switch (stage) {
    RowStage.starting ||
    RowStage.waiting ||
    RowStage.canceling ||
    RowStage.queued ||
    RowStage.working => true,
    _ => false,
  };
}

class _Refusal implements Exception {
  const _Refusal(this.reason);

  final String reason;
}

typedef _Target = ({
  String thread,
  bool busy,
  Future<void> Function(String message) send,
});

typedef _Followed = ({
  BridgeWorker? worker,
  String title,
  String? assignment,
  RowNews? news,
});

typedef _Run = ({(String, String) place, BridgeWorker worker, String title});

typedef _AgentTurns = ({Object seen, List<BridgeTurn> turns});

const _halted = {BridgeThreadState.completed, BridgeThreadState.failed};

bool _occupied(BridgeThreadSummary thread) =>
    thread.running || (thread.state != null && !_halted.contains(thread.state));

class RowAgents extends ChangeNotifier {
  RowAgents(this._workspace, this._session) {
    _workspace.starts.addListener(_startsChanged);
    _signals.addListener(_sessionChanged);
    _startsChanged();
  }

  static const askAbove = 5;
  static const burst = Duration(milliseconds: 300);
  static const again = Duration(seconds: 15);

  final WorkspaceState _workspace;
  final SessionState _session;

  final asking = ValueNotifier<ManyRows?>(null);

  void Function(String news)? announce;

  late final _signals = Listenable.merge([
    _session.recent,
    _session.hostProblems,
    _session.agents.list,
    _session.current,
  ]);

  final _settling = <String>{};
  final _handling = <String>{};
  final _told = <String>{};
  final _lanes = <String, Future<void>>{};
  final _runs = <String, _Run>{};
  final _followed = <(String, String), _Followed>{};
  final _turns = <(String, String), _AgentTurns>{};
  final _reading = <(String, String)>{};
  Timer? _collect;
  Timer? _later;
  bool _disposed = false;

  SessionState get session => _session;

  List<BridgeStart> get _starts => _workspace.starts.value;

  List<AssignHost> get hosts => [
    for (final address in _session.hostAddresses)
      if (_session.environmentOf(address) case final environment?
          when connected(environment))
        (
          environment: environment,
          name: _session.hostNameOf(address),
          local: address == null,
        ),
  ];

  List<(AssignHost, BridgeAgent)> get persistent => [
    for (final host in hosts)
      for (final hosted in _session.agents.list.value)
        if (_session.environmentOf(hosted.address) == host.environment)
          (host, hosted.agent),
  ];

  HostAgent? hosted(BridgeAssign assign) => assign.agent == null
      ? null
      : _session.agents.list.value
            .where(
              (hosted) =>
                  hosted.agent.id == assign.agent!.id &&
                  _session.environmentOf(hosted.address) == assign.host,
            )
            .firstOrNull;

  void show(HostAgent hosted) {
    _session.revealThread?.call();
    unawaited(_session.agents.show(hosted));
  }

  Future<HostChoices> choicesOn(AssignHost at) async {
    final host = _session.hostIn(at.environment)?.host;
    if (host == null) return noChoices;
    Future<List<T>> listed<T>(Future<List<T>> read) =>
        read.onError((_, _) => const []);
    final projects = listed(host.hostProjects());
    final providers = await listed(host.providers());
    final known = {
      if (at.local)
        for (final root in _session.projects.roots.value)
          root: projectName(root),
      for (final project in await projects) project.root: project.title,
    };
    return (
      projects: [
        for (final MapEntry(key: root, value: name) in known.entries)
          (root: root, name: name),
      ],
      providers: providers,
      favorites: await listed(host.favorites()),
      model: _session.modelToStart(providers),
    );
  }

  Future<List<BridgeModelFavorite>?> star(
    String environment,
    BridgeModelFavorite model,
  ) => _session.attempt(() async {
    final host = _session.hostIn(environment)!.host;
    final next = toggleModelFavorite(await host.favorites(), model);
    await host.setFavorites(next);
    return next;
  }, 'save the favorite models');

  bool connected(String host) => _session.hostIn(host) != null;

  @override
  void dispose() {
    _disposed = true;
    _collect?.cancel();
    _later?.cancel();
    _workspace.starts.removeListener(_startsChanged);
    _signals.removeListener(_sessionChanged);
    asking.dispose();
    super.dispose();
  }

  void _sessionChanged() {
    if (_disposed) return;
    _tell();
    notifyListeners();
    _advance();
  }

  void _startsChanged() {
    _settling.retainAll([
      for (final start in _starts)
        if (start.state == BridgeStartState.asked) start.id,
    ]);
    if (_unconfirmed.isNotEmpty) {
      _collect?.cancel();
      _collect = Timer(burst, _confirm);
    }
    for (final start in _starts) {
      final place = (start.table, start.row);
      if (_followed[place]?.assignment != start.id) {
        _follow(place, _startWork(start, null), start.title);
      }
    }
    _tell();
    notifyListeners();
    _advance();
  }

  Iterable<BridgeStart> get _unconfirmed => _starts.where(
    (start) =>
        start.state == BridgeStartState.asked && !_settling.contains(start.id),
  );

  void _confirm() {
    if (_disposed || asking.value != null) return;
    final groups = <String, List<BridgeStart>>{};
    for (final start in _unconfirmed) {
      (groups[start.automation] ??= []).add(start);
    }
    final few = <BridgeStart>[];
    for (final starts in groups.values) {
      if (starts.length > askAbove) {
        asking.value ??= ManyRows(starts, (count) => _assign(starts, count));
      } else {
        few.addAll(starts);
      }
    }
    _settle(few, _confirmed);
  }

  void _assign(List<BridgeStart> starts, int count) {
    asking.value = null;
    _settle(starts.take(count), _confirmed);
    _settle(starts.skip(count), _declined);
    _confirm();
  }

  Future<void> _confirmed(List<String> starts) =>
      _workspace.workspace.confirmStarts(starts: starts);

  Future<void> _declined(List<String> starts) async {
    for (final start in starts) {
      await _workspace.workspace.dropStart(start: start);
    }
  }

  void _settle(
    Iterable<BridgeStart> starts,
    Future<void> Function(List<String> starts) change,
  ) {
    final ids = [for (final start in starts) start.id];
    if (ids.isEmpty) return;
    _settling.addAll(ids);
    unawaited(() async {
      try {
        await change(ids);
      } on Object catch (error) {
        if (_disposed) return;
        _settling.removeAll(ids);
        if (_told.add(ids.first)) _notSaved(error);
        _tryLater();
      }
    }());
  }

  void _notSaved(Object error) =>
      _workspace.report('Liquid did not save this: $error');

  Future<bool> _changed(Future<bool> Function() change) async {
    try {
      return await change();
    } on Object catch (error) {
      if (!_disposed) _notSaved(error);
      return true;
    }
  }

  void _advance() {
    for (final start in _starts) {
      if (start.state == BridgeStartState.asked ||
          start.state == BridgeStartState.refused ||
          !connected(start.to.host) ||
          !_handling.add(start.id)) {
        continue;
      }
      final before = _lanes[start.to.host] ?? Future.value();
      _lanes[start.to.host] = before
          .then((_) => _handle(start))
          .whenComplete(() => _handled(start));
    }
  }

  void _handled(BridgeStart start) {
    _handling.remove(start.id);
    final now = _starts.where((known) => known.id == start.id).firstOrNull;
    if (!_disposed && now != null && now.state != start.state) _advance();
  }

  void _tryLater() {
    if (_disposed) return;
    _later?.cancel();
    _later = Timer(again, () {
      _confirm();
      _advance();
    });
  }

  Future<void> _handle(BridgeStart asked) async {
    if (_disposed) return;
    final at = _session.hostIn(asked.to.host);
    if (at == null) return;
    try {
      final start = (await _workspace.workspace.starts())
          .where((known) => known.id == asked.id)
          .firstOrNull;
      switch (start?.state) {
        case BridgeStartState.ready || BridgeStartState.sending:
          await _begin(start!, at.host);
        case BridgeStartState.canceled:
          await _withdraw(start!, at.host, start.thread!);
        case BridgeStartState.asked || BridgeStartState.refused || null:
          return;
      }
    } on Object catch (error) {
      if (_disposed) return;
      if (_told.add(asked.id)) {
        _workspace.report(
          'Liquid could not assign “${titled(asked.title)}”: $error',
        );
      }
      _tryLater();
    }
  }

  Future<void> _begin(BridgeStart start, HostBackend host) async {
    if (start.thread case final sent?) {
      final bool taken;
      try {
        taken = await _taken(host, sent, start.id);
      } on Object {
        return _tryLater();
      }
      if (taken) {
        if (start.state == BridgeStartState.ready) {
          await _workspace.workspace.sendStart(start: start.id, thread: sent);
        }
        return _accept(start, host, sent);
      }
    }
    final order = await _workspace.workspace.startOrder(start: start.id);
    if (order == null) return;
    final title = titled(order.title);
    if (order.stale case final reason?) {
      if (await _workspace.workspace.dropStart(start: start.id)) {
        _session.notify(
          NoticeLevel.warning,
          '“${start.name}” did not assign “$title”: $reason.',
        );
      }
      return;
    }
    final _Target target;
    try {
      target = await _targetOf(start, order, host);
    } on _Refusal catch (refusal) {
      return _refuse(start, host, refusal.reason);
    } on Object catch (error) {
      if (!identical(_session.hostIn(start.to.host)?.host, host)) return;
      return _refuse(start, host, '$error');
    }
    if (target.busy) {
      if (!await _workspace.workspace.dropStart(start: start.id)) return;
      _session.notify(
        NoticeLevel.info,
        '${start.to.agent?.name ?? 'An agent'} is already working on “$title”.',
        open: () => unawaited(openWorker(order.previous!)),
        openLabel: 'Open thread',
      );
      return;
    }
    final sends = await _workspace.workspace.sendStart(
      start: start.id,
      thread: target.thread,
    );
    if (!sends) return;
    try {
      await target.send(order.message);
    } on Object catch (error) {
      final bool taken;
      try {
        taken = await _taken(host, target.thread, start.id);
      } on Object {
        return _tryLater();
      }
      if (!taken) return _refuse(start, host, '$error', thread: target.thread);
    }
    await _accept(start, host, target.thread);
  }

  Future<BridgeHostThread?> _listedOn(HostBackend host, String thread) async =>
      (await host.threads())
          .where((listed) => listed.thread.id == thread)
          .firstOrNull;

  Future<T> _in<T>(
    HostBackend host,
    String root,
    String thread,
    Future<T> Function(SessionBackend session) use,
  ) async {
    final session = await host.open(root, thread);
    try {
      return await use(session);
    } finally {
      session.close();
    }
  }

  Future<BridgeTurn?> _turnOn(
    HostBackend host,
    String thread,
    String assignment, [
    Future<void> Function(SessionBackend session, BridgeTurn turn)? use,
  ]) async {
    final listed = await _listedOn(host, thread);
    if (listed == null) return null;
    return _in(host, listed.root, thread, (session) async {
      final turn = _turnOf(await session.turns(), assignment);
      if (turn != null) await use?.call(session, turn);
      return turn;
    });
  }

  Future<bool> _taken(
    HostBackend host,
    String thread,
    String assignment,
  ) async => await _turnOn(host, thread, assignment) != null;

  Future<BridgeTurn?> _halt(
    HostBackend host,
    String thread,
    String assignment,
  ) => _turnOn(
    host,
    thread,
    assignment,
    (session, turn) => switch (turn.status) {
      BridgeTurnStatus.running => session.stop(),
      BridgeTurnStatus.queued => session.cancelQueued(turn.number),
      _ => Future.value(),
    },
  );

  static bool _goesOn(BridgeTurn? turn) => switch (turn?.status) {
    BridgeTurnStatus.queued || BridgeTurnStatus.running => true,
    _ => false,
  };

  static BridgeTurn? _turnOf(List<BridgeTurn> turns, String assignment) =>
      assignment.isEmpty
      ? null
      : turns
            .where(
              (turn) => turn.prompt.contains('\nAssignment: $assignment\n'),
            )
            .lastOrNull;

  Future<_Target> _targetOf(
    BridgeStart start,
    BridgeOrder order,
    HostBackend host,
  ) async {
    final previous = switch (order.previous) {
      final worker?
          when worker.host == start.to.host &&
              worker.agent?.id == start.to.agent?.id =>
        worker,
      _ => null,
    };
    if (start.to.agent case final named?) {
      final agent = (await host.agents())
          .where((agent) => agent.id == named.id)
          .firstOrNull;
      if (agent == null) {
        throw _Refusal('${named.name} is no longer on ${start.to.hostName}');
      }
      return (
        thread: agent.thread,
        busy:
            previous != null &&
            _goesOn(await _turnOn(host, previous.thread, previous.assignment)),
        send: (message) => _in(
          host,
          agent.root,
          agent.thread,
          (session) => session.send(message, steer: false),
        ),
      );
    }
    final wanted = start.to.thread!;
    if (wanted.root.isEmpty) {
      throw const _Refusal('the step names no project yet');
    }
    if (wanted.model.model.isEmpty) {
      throw const _Refusal('the step names no model yet');
    }
    final listed = await host.threads();
    BridgeHostThread? known(String? id) => listed
        .where((entry) => entry.thread.id == id && entry.root == wanted.root)
        .firstOrNull;
    final earlier = known(previous?.thread);
    if (earlier != null && !earlier.thread.archived) {
      return (
        thread: earlier.thread.id,
        busy: _occupied(earlier.thread),
        send: (message) => _goOn(host, earlier, wanted, message),
      );
    }
    final sent = start.thread == previous?.thread ? null : start.thread;
    final elsewhere = listed.any(
      (entry) => entry.thread.id == sent && entry.root != wanted.root,
    );
    final thread = sent == null || elsewhere ? newThreadId() : sent;
    return (
      thread: thread,
      busy: false,
      send: (message) => _startNew(host, thread, order.title, wanted, message),
    );
  }

  Future<void> _goOn(
    HostBackend host,
    BridgeHostThread earlier,
    BridgeNewThread wanted,
    String message,
  ) => _in(host, earlier.root, earlier.thread.id, (session) async {
    if (await session.permissions() != wanted.permissions) {
      await session.setPermissions(wanted.permissions);
    }
    if (!sameContent(await session.model(), wanted.model)) {
      await session.setModel(wanted.model);
    }
    await session.send(message, steer: false);
  });

  Future<void> _startNew(
    HostBackend host,
    String thread,
    String title,
    BridgeNewThread wanted,
    String message,
  ) async {
    final git = host.listedGit(wanted.root);
    final String? base;
    try {
      base = (await git.status()).repository ? await defaultRef(git) : null;
    } finally {
      git.close();
    }
    final standIn = await host.modelFallback(wanted.model, wanted.root);
    final started = await host.start(
      wanted.root,
      message,
      standIn?.choice ?? wanted.model,
      thread: thread,
      title: title.isEmpty ? null : title,
      base: base,
      permissions: wanted.permissions,
    );
    started.close();
  }

  Future<void> _accept(
    BridgeStart start,
    HostBackend host,
    String thread,
  ) async {
    final ran = await _workspace.edited(
      _workspace.workspace.acceptStart(start: start.id),
    );
    if (_disposed) return;
    if (ran == null) return _withdraw(start, host, thread);
    final place = (start.table, start.row);
    final worker = BridgeWorker(
      host: start.to.host,
      hostName: start.to.hostName,
      thread: thread,
      agent: start.to.agent,
      assignment: start.id,
    );
    _followed[place] = (
      worker: worker,
      title: start.title,
      assignment: start.id,
      news: RowNews.nothing,
    );
    if (ran.action case final action?) {
      _runs[action] = (place: place, worker: worker, title: start.title);
    }
    _workspace.ran([ran]);
    unawaited(_session.loadThreads());
  }

  Future<void> _withdraw(
    BridgeStart start,
    HostBackend host,
    String thread,
  ) async {
    final BridgeTurn? turn;
    try {
      turn = await _halt(host, thread, start.id);
    } on Object {
      return _tryLater();
    }
    await _workspace.workspace.dropStart(start: start.id);
    if (_disposed || turn == null) return;
    _session.notify(
      NoticeLevel.info,
      '${start.to.agent?.name ?? 'An agent'} had already taken '
      '“${titled(start.title)}” and ${_goesOn(turn) ? 'was stopped' : 'ended'}. '
      'The row was not changed.',
    );
  }

  Future<void> _refuse(
    BridgeStart start,
    HostBackend host,
    String reason, {
    String? thread,
  }) async {
    final told = reason.replaceFirst(RegExp(r'\.+$'), '');
    final refused = await _workspace.workspace.refuseStart(
      start: start.id,
      reason: told,
    );
    if (_disposed) return;
    if (!refused) {
      if (thread != null) await _withdraw(start, host, thread);
      return;
    }
    _session.notify(
      NoticeLevel.error,
      '“${start.name}” did not run: $told. Nothing was changed.',
      open: () => retry(start),
      openLabel: 'Try again',
    );
  }

  void retry(BridgeStart start) => unawaited(
    _changed(() => _workspace.workspace.retryStart(start: start.id)),
  );

  void dismiss(BridgeStart start) => unawaited(
    _changed(() => _workspace.workspace.dropStart(start: start.id)),
  );

  Future<void> cancel(BridgeStart start) async {
    if (await _changed(
      () => _workspace.workspace.cancelStart(start: start.id),
    )) {
      return;
    }
    if (_disposed ||
        !_runs.values.any((run) => run.worker.assignment == start.id)) {
      return;
    }
    _session.notify(
      NoticeLevel.info,
      '${start.to.agent?.name ?? 'The agent'} already works on '
      '“${titled(start.title)}”.',
    );
  }

  void _follow((String, String) place, RowWork work, String title) {
    final assignment = work.start?.id ?? work.worker?.assignment;
    final known = _followed[place];
    _followed[place] = (
      worker: work.worker,
      title: title,
      assignment: assignment,
      news: known != null && known.assignment == assignment
          ? known.news
          : newsOf(work),
    );
  }

  RowWork? follow(
    String table,
    String row,
    BridgeWorker? worker,
    String title,
  ) {
    final work = of(table, row, worker);
    if (work == null) {
      _followed.remove((table, row));
    } else {
      _follow((table, row), work, title);
    }
    return work;
  }

  void _tell() {
    for (final MapEntry(key: place, value: known)
        in _followed.entries.toList()) {
      final work = of(place.$1, place.$2, known.worker);
      if (work == null) continue;
      if ((work.start?.id ?? work.worker?.assignment) != known.assignment) {
        _follow(place, work, known.title);
        continue;
      }
      final news = newsOf(work);
      if (news == null || news == known.news) continue;
      _followed[place] = (
        worker: known.worker,
        title: known.title,
        assignment: known.assignment,
        news: news,
      );
      if (known.news != null && news != RowNews.nothing) {
        announce?.call('“${titled(known.title)}”: ${news.word}');
      }
    }
  }

  RowNews? newsOf(RowWork work) => switch (work.stage) {
    RowStage.refused => RowNews.refused,
    RowStage.starting ||
    RowStage.waiting ||
    RowStage.canceling ||
    RowStage.queued ||
    RowStage.stopped => RowNews.nothing,
    RowStage.completed when work.agent != null => RowNews.completed,
    RowStage.working || RowStage.completed => switch (threadWord(
      _session,
      work.listed!,
    )) {
      ThreadWord.approval => RowNews.approval,
      ThreadWord.input => RowNews.input,
      ThreadWord.failed => RowNews.failed,
      ThreadWord.reconnecting || ThreadWord.offline => null,
      ThreadWord.none || ThreadWord.woke || ThreadWord.done
          when work.stage == RowStage.completed =>
        RowNews.completed,
      _ => RowNews.nothing,
    },
    _ => null,
  };

  HostThread? _listedAs(BridgeWorker worker) => _session.recent.value
      .where(
        (listed) =>
            listed.environment == worker.host &&
            listed.thread.id == worker.thread,
      )
      .firstOrNull;

  bool _linked(String host) => _session.hostAddresses.any(
    (address) => _session.lastAnsweredAt(address, host),
  );

  RowWork? of(String table, String row, BridgeWorker? worker) {
    final start = _starts
        .where((start) => start.table == table && start.row == row)
        .firstOrNull;
    if (start != null) return _startWork(start, worker);
    if (worker == null) return null;
    final listed = _listedAs(worker);
    if (listed == null) {
      return RowWork(
        connected(worker.host)
            ? _session.recent.value.any(
                    (listed) => listed.environment == worker.host,
                  )
                  ? RowStage.deleted
                  : RowStage.unknown
            : _linked(worker.host)
            ? RowStage.offline
            : RowStage.elsewhere,
        worker: worker,
      );
    }
    if (worker.agent != null) return _agentWork(worker, listed);
    return RowWork(
      listed.thread.archived
          ? RowStage.archived
          : _occupied(listed.thread)
          ? RowStage.working
          : RowStage.completed,
      worker: worker,
      listed: listed,
    );
  }

  RowWork _startWork(BridgeStart start, BridgeWorker? worker) => RowWork(
    switch (start.state) {
      BridgeStartState.refused => RowStage.refused,
      BridgeStartState.canceled => RowStage.canceling,
      _ when connected(start.to.host) => RowStage.starting,
      _ => RowStage.waiting,
    },
    start: start,
    worker: worker,
  );

  RowWork _agentWork(BridgeWorker worker, HostThread listed) {
    final turns = _turnsOf(listed);
    final turn = turns == null ? null : _turnOf(turns, worker.assignment);
    return RowWork(
      switch (turn?.status) {
        BridgeTurnStatus.queued => RowStage.queued,
        BridgeTurnStatus.running => RowStage.working,
        BridgeTurnStatus.completed => RowStage.completed,
        BridgeTurnStatus.aborted => RowStage.stopped,
        null => RowStage.unknown,
      },
      worker: worker,
      listed: listed,
      turn: turn,
      ahead: turn == null
          ? 0
          : turns!
                .where(
                  (other) =>
                      other.number < turn.number &&
                      (other.status == BridgeTurnStatus.queued ||
                          other.status == BridgeTurnStatus.running),
                )
                .length,
    );
  }

  List<BridgeTurn>? _turnsOf(HostThread listed) {
    final key = (listed.environment, listed.thread.id);
    final seen = (
      listed.thread.updatedMs,
      listed.thread.state,
      listed.thread.running,
      listed.thread.signals.run,
    );
    final known = _turns[key];
    if (known?.seen != seen &&
        _session.answers(listed.address) &&
        _reading.add(key)) {
      unawaited(_readTurns(key, listed, seen));
    }
    return known?.turns;
  }

  Future<void> _readTurns(
    (String, String) key,
    HostThread listed,
    Object seen,
  ) async {
    var turns = _turns[key]?.turns ?? const <BridgeTurn>[];
    try {
      turns = await _in(
        listed.host,
        listed.root,
        listed.thread.id,
        (session) => session.turns(),
      );
    } on Object catch (_) {}
    _turns[key] = (seen: seen, turns: turns);
    _reading.remove(key);
    if (_disposed) return;
    _tell();
    notifyListeners();
  }

  Future<void> openWorker(BridgeWorker worker) async {
    final listed =
        _listedAs(worker) ??
        await _session.findThread(worker.host, worker.thread);
    if (listed == null) {
      _session.notify(
        NoticeLevel.warning,
        connected(worker.host)
            ? 'This thread is no longer on ${worker.hostName}.'
            : 'Liquid is not connected to ${worker.hostName}. Connect it in '
                  'Settings › Agent hosts.',
      );
      return;
    }
    _session.revealThread?.call();
    await _session.openListed(listed);
  }

  Future<void> stop(BridgeWorker worker) => _session.act(() async {
    final listed =
        _listedAs(worker) ??
        await _session.findThread(worker.host, worker.thread);
    if (listed == null) return openWorker(worker);
    final turn = await _halt(listed.host, worker.thread, worker.assignment);
    if (_disposed || _goesOn(turn)) return;
    _session.notify(
      NoticeLevel.info,
      '${worker.agent?.name ?? 'The agent'} no longer works on this row, so '
      'nothing was stopped.',
      open: () => unawaited(openWorker(worker)),
      openLabel: 'Open thread',
    );
  }, 'stop the agent');

  void reverted(List<String> actions) {
    for (final action in actions) {
      final run = _runs.remove(action);
      if (run == null) continue;
      final (:place, :worker, :title) = run;
      _followed.remove(place);
      if (!(of('', '', worker)?.busy ?? false)) continue;
      _session.notify(
        NoticeLevel.info,
        'The row is back as it was. '
        '${worker.agent?.name ?? 'The agent'} still works on '
        '“${titled(title)}”.',
        open: () => unawaited(stop(worker)),
        openLabel: 'Stop',
      );
    }
  }
}
