import 'dart:async';

import 'package:flutter/foundation.dart';

import '../rust/api/agents.dart';
import '../rust/api/automation.dart';
import '../rust/api/session.dart';
import '../rust/api/thread.dart';
import '../session/agents_state.dart';
import '../session/backend.dart';
import '../session/model_favorites.dart';
import '../session/projects.dart';
import '../session/session_state.dart';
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
  String title,
  bool busy,
  Future<void> Function(String message) send,
});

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

  late final _signals = Listenable.merge([
    _session.recent,
    _session.hostProblems,
    _session.agents.list,
    _session.current,
  ]);

  final _confirmed = <String>{};
  final _handling = <String>{};
  final _told = <String>{};
  final _lanes = <String, Future<void>>{};
  final _runs = <String, BridgeWorker>{};
  final _turns = <(String, String), _AgentTurns>{};
  final _reading = <(String, String)>{};
  Timer? _collect;
  Timer? _later;
  bool _disposed = false;

  SessionState get session => _session;

  List<BridgeStart> get _starts => _workspace.starts.value;

  static String _key(BridgeStart start) => '${start.id} ${start.assignment}';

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

  Future<BridgeAssign?> newThread(String area) async {
    final host = hosts.where((host) => host.local).firstOrNull;
    return host == null
        ? null
        : assignNewThread(host, await choicesOn(host), area, '');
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
    notifyListeners();
    _advance();
  }

  void _startsChanged() {
    final asked = {
      for (final start in _starts)
        if (start.refused == null) _key(start),
    };
    _confirmed.retainAll(asked);
    _confirmed.addAll([
      for (final start in _starts)
        if (start.refused == null && start.thread != null) _key(start),
    ]);
    if (_unconfirmed.isNotEmpty) {
      _collect?.cancel();
      _collect = Timer(burst, _confirm);
    }
    notifyListeners();
    _advance();
  }

  Iterable<BridgeStart> get _unconfirmed => _starts.where(
    (start) => start.refused == null && !_confirmed.contains(_key(start)),
  );

  void _confirm() {
    if (_disposed || asking.value != null) return;
    final groups = <String, List<BridgeStart>>{};
    for (final start in _unconfirmed) {
      (groups[start.automation] ??= []).add(start);
    }
    for (final starts in groups.values) {
      if (starts.length > askAbove) {
        asking.value ??= ManyRows(starts, (count) => _assign(starts, count));
      } else {
        _confirmed.addAll(starts.map(_key));
      }
    }
    _advance();
  }

  void _assign(List<BridgeStart> starts, int count) {
    asking.value = null;
    _confirmed.addAll(starts.take(count).map(_key));
    for (final start in starts.skip(count)) {
      _drop(start);
    }
    _confirm();
  }

  void _drop(BridgeStart start) =>
      unawaited(_try(() => _workspace.workspace.dropStart(start: start.id)));

  Future<void> _try(Future<void> Function() change) async {
    try {
      await change();
    } on Object catch (error) {
      if (!_disposed) _workspace.report('Liquid did not save this: $error');
    }
  }

  void _advance() {
    for (final start in _starts) {
      if (start.refused != null ||
          !_confirmed.contains(_key(start)) ||
          !connected(start.to.host) ||
          !_handling.add(start.id)) {
        continue;
      }
      final before = _lanes[start.to.host] ?? Future.value();
      _lanes[start.to.host] = before
          .then((_) => _handle(start.id))
          .whenComplete(() => _handling.remove(start.id));
    }
  }

  void _tryLater() {
    if (_disposed) return;
    _later?.cancel();
    _later = Timer(again, _advance);
  }

  Future<void> _handle(String id) async {
    if (_disposed) return;
    final start = _starts.where((known) => known.id == id).firstOrNull;
    if (start == null || start.refused != null) return;
    final at = _session.hostIn(start.to.host);
    if (at == null) return;
    try {
      await _begin(start, at.host);
    } on Object catch (error) {
      if (_disposed) return;
      if (_told.add(_key(start))) {
        _workspace.report('Liquid could not assign “${start.title}”: $error');
      }
      _tryLater();
    }
  }

  Future<void> _begin(BridgeStart start, HostBackend host) async {
    if (start.thread case final sent?) {
      final bool taken;
      try {
        taken = await _taken(host, sent, start.assignment);
      } on Object {
        return _tryLater();
      }
      if (taken) {
        return _accept(start, sent, start.to.agent?.name ?? start.title);
      }
    }
    final order = await _workspace.workspace.startOrder(start: start.id);
    if (order.stale case final reason?) {
      await _workspace.workspace.dropStart(start: start.id);
      _session.notify(
        NoticeLevel.warning,
        '“${start.name}” did not assign “${order.title}”: $reason.',
      );
      return;
    }
    final _Target target;
    try {
      target = await _targetOf(start, order, host);
    } on _Refusal catch (refusal) {
      return _refuse(start, refusal.reason);
    } on Object catch (error) {
      if (!identical(_session.hostIn(start.to.host)?.host, host)) return;
      return _refuse(start, '$error');
    }
    if (target.busy) {
      await _workspace.workspace.dropStart(start: start.id);
      _session.notify(
        NoticeLevel.info,
        '${start.to.agent?.name ?? 'An agent'} is already working on '
        '“${order.title}”.',
        open: () => unawaited(openWorker(order.previous!)),
        openLabel: 'Open thread',
      );
      return;
    }
    await _workspace.workspace.sendStart(
      start: start.id,
      thread: target.thread,
    );
    try {
      await target.send(order.message);
    } on Object catch (error) {
      final bool taken;
      try {
        taken = await _taken(host, target.thread, start.assignment);
      } on Object {
        return _tryLater();
      }
      if (!taken) return _refuse(start, '$error');
    }
    await _accept(start, target.thread, target.title);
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

  Future<bool> _taken(
    HostBackend host,
    String thread,
    String assignment,
  ) async {
    final listed = await _listedOn(host, thread);
    if (listed == null) return false;
    final turns = await _in(host, listed.root, thread, (open) => open.turns());
    return _turnOf(turns, assignment) != null;
  }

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
        title: agent.name,
        busy: previous != null && await _stillDoing(host, previous, agent.root),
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
        title: earlier.thread.title,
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
      title: order.title,
      busy: false,
      send: (message) => _startNew(host, thread, order.title, wanted, message),
    );
  }

  Future<bool> _stillDoing(
    HostBackend host,
    BridgeWorker worker,
    String root,
  ) async {
    if (await _listedOn(host, worker.thread) == null) return false;
    final turns = await _in(host, root, worker.thread, (open) => open.turns());
    return switch (_turnOf(turns, worker.assignment)?.status) {
      BridgeTurnStatus.queued || BridgeTurnStatus.running => true,
      _ => false,
    };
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

  Future<void> _accept(BridgeStart start, String thread, String title) async {
    final ran = await _workspace.edited(
      _workspace.workspace.acceptStart(start: start.id, title: title),
    );
    if (_disposed) return;
    if (ran.action case final action?) {
      _runs[action] = BridgeWorker(
        host: start.to.host,
        hostName: start.to.hostName,
        thread: thread,
        title: title,
        agent: start.to.agent,
        assignment: start.assignment,
      );
    }
    _workspace.ran([ran]);
    unawaited(_session.loadThreads());
  }

  Future<void> _refuse(BridgeStart start, String reason) async {
    final told = reason.replaceFirst(RegExp(r'\.+$'), '');
    await _workspace.workspace.refuseStart(start: start.id, reason: told);
    if (_disposed) return;
    _session.notify(
      NoticeLevel.error,
      '“${start.name}” did not run: $told. Nothing was changed.',
      open: () => retry(start),
      openLabel: 'Try again',
    );
  }

  void retry(BridgeStart start) {
    _confirmed.add(_key(start));
    unawaited(_try(() => _workspace.workspace.retryStart(start: start.id)));
  }

  void dismiss(BridgeStart start) => _drop(start);

  void cancel(BridgeStart start) => start.thread == null
      ? _drop(start)
      : unawaited(
          _try(
            () => _workspace.workspace.refuseStart(
              start: start.id,
              reason:
                  'You canceled it. ${start.to.hostName} may have taken it '
                  'already',
            ),
          ),
        );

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
    if (start != null) {
      return RowWork(
        start.refused != null
            ? RowStage.refused
            : connected(start.to.host)
            ? RowStage.starting
            : RowStage.waiting,
        start: start,
        worker: worker,
      );
    }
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
    if (!_disposed) notifyListeners();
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

  Future<void> stop(RowWork work) async {
    final (:host, :root, :thread) = (
      host: work.listed!.host,
      root: work.listed!.root,
      thread: work.listed!.thread.id,
    );
    await _session.act(
      () => _in(
        host,
        root,
        thread,
        (session) => switch (work) {
          RowWork(stage: RowStage.queued, :final turn?) => session.cancelQueued(
            turn.number,
          ),
          _ => session.stop(),
        },
      ),
      'stop the agent',
    );
  }

  void reverted(List<String> actions) {
    for (final action in actions) {
      final worker = _runs.remove(action);
      if (worker == null) continue;
      final work = of('', '', worker);
      if (work == null || !work.busy) continue;
      _session.notify(
        NoticeLevel.info,
        'The row is back as it was. '
        '${worker.agent?.name ?? 'The agent'} still works on '
        '“${worker.title}”.',
        open: () => unawaited(stop(work)),
        openLabel: 'Stop',
      );
    }
  }
}
