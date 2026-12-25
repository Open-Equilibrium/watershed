import 'dart:async';

import 'package:flutter/foundation.dart';

import '../agent/thread_word.dart';
import '../rust/api/automation.dart';
import '../rust/api/hosts.dart';
import '../rust/api/session.dart';
import '../rust/api/thread.dart';
import '../session/backend.dart';
import '../session/session_state.dart';
import 'known_agents.dart';
import 'lookup.dart';
import 'same_content.dart';
import 'shared_threads.dart';
import 'workspace_state.dart';

class ManyRows(
  final List<BridgeStart> starts,
  final void Function(int count) _assign,
) {
  void assign(int count) => _assign(count);
}

enum RowStage() {
  asks,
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

enum RowNews(final String word) {
  nothing(''),
  approval('Pending Approval'),
  input('Awaiting Input'),
  refused('Didn’t start'),
  failed('Failed'),
  completed('Completed'),
}

class const RowWork(
  final RowStage stage, {
  final BridgeStart? start,
  final BridgeWorker? worker,
  final HostThread? listed,
  final BridgeTurn? turn,
  final int ahead = 0,
}) {
  BridgeNamedAgent? get agent => worker?.agent ?? start?.to.agent;

  int get rows => start == null ? worker?.rows ?? 1 : 1;

  String get hostName => worker?.hostName ?? start!.to.hostName;

  bool get busy => switch (stage) {
    .asks || .starting || .waiting || .canceling || .queued || .working => true,
    _ => false,
  };
}

class const _Refusal(final String reason) implements Exception;

typedef _Reached = ({String? address, HostBackend host});

typedef _Target = ({
  String thread,
  bool busy,
  int? before,
  Future<void> Function(String message) send,
});

typedef _Followed = ({
  BridgeWorker? worker,
  String title,
  String? assignment,
  RowNews? news,
});

typedef _Run = ({
  List<(String, String)> places,
  BridgeWorker worker,
  String title,
});

(String, String) _placeOf(BridgeStart start) => switch (start) {
  BridgeStart(:final row?) => (row.table, row.row),
  _ => (start.comment!.comment, start.to.agent!.id),
};

typedef _AgentTurns = ({Object seen, List<BridgeTurn> turns});

class _Asked(final HostBackend host, final Future<BridgeHostAccess> answer) {
  BridgeHostAccess? access;
}

const _halted = {BridgeThreadState.completed, BridgeThreadState.failed};

bool _occupied(BridgeThreadSummary thread) =>
    thread.running || (thread.state != null && !_halted.contains(thread.state));

class RowAgents(final WorkspaceState _workspace, final SessionState _session)
    extends ChangeNotifier {
  this {
    _workspace.starts.addListener(_startsChanged);
    _signals.addListener(_sessionChanged);
    _workspace.localModel.addListener(_advance);
    _addresses = _session.hostAddresses.toSet();
    unawaited(_unlinkForgotten());
    _askHosts();
    _startsChanged();
    known;
  }

  static const askAbove = 5;
  static const burst = Duration(milliseconds: 300);
  static const again = Duration(seconds: 15);

  late final _shared = SharedThreads(_workspace, _session);

  late final known = KnownAgents(_workspace.workspace, _session);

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
  final _unsaved = <String>{};
  final _before = <String, int>{};
  final _lanes = <String, Future<void>>{};
  final _runs = <String, _Run>{};
  final _followed = <(String, String), _Followed>{};
  final _turns = <(String, String), _AgentTurns>{};
  final _reading = <(String, String)>{};
  final _asked = <String, _Asked>{};
  Set<String?> _addresses = const {};
  Timer? _collect;
  Timer? _later;
  bool _disposed = false;

  SessionState get session => _session;

  WorkspaceState get workspace => _workspace;

  List<BridgeStart> get _starts => _workspace.starts.value;

  bool connected(String host) => _session.hostIn(host) != null;

  bool _connects(String environment, HostBackend host) =>
      _session.hostsIn(environment).any((at) => identical(at.host, host));

  bool onLinkedHost(String host) =>
      host != _workspace.agentWork.knownHosts.value.thisComputer &&
      !_session.lastAnsweredAt(null, host);

  Iterable<({String id, String name, String address, bool linked})>
  get linkedHosts => [
    for (final address in _session.hostAddresses)
      if (address != null)
        (
          id: _session.environmentOf(address) ?? '',
          name: _session.hostNameOf(address),
          address: address,
          linked: true,
        ),
  ];

  BridgeHostAccess? accessOn(String host) => switch (_reached(host)) {
    (:final address?, host: _) => _asked[address]?.access,
    (address: null, host: _) => .ready,
    null => null,
  };

  _Reached? _reached(String host, [BridgeStart? start]) {
    final reached = _session.hostsIn(host);
    if (start?.over case final over?) {
      final same = reached.where((at) => at.host.pairing == over).firstOrNull;
      if (same != null || start!.held) return same;
    }
    return reached
            .where((at) => _asked[at.address]?.access != .refused)
            .firstOrNull ??
        reached.firstOrNull;
  }

  Future<Map<String, Object>> _unanswered(String host) async {
    final failed = <String, Object>{};
    await Future.wait([
      for (final (:address, :host) in _session.hostsIn(host))
        if (address != null)
          _ask(address, host).then(
            (_) {},
            onError: (Object error) {
              failed[address] = error;
            },
          ),
    ]);
    return failed;
  }

  Future<BridgeHostAccess> _ask(String address, HostBackend host) {
    final known = _asked[address];
    if (known != null && identical(known.host, host)) return known.answer;
    final asked = _Asked(
      host,
      host.answerTo(_workspace.workspace, _session.hostNameOf(address)),
    );
    _asked[address] = asked;
    return asked.answer.then(
      (access) {
        asked.access = access;
        if (!_disposed) notifyListeners();
        return access;
      },
      onError: (Object error, StackTrace stack) {
        if (identical(_asked[address], asked)) _asked.remove(address);
        _tryLater();
        return Future<BridgeHostAccess>.error(error, stack);
      },
    );
  }

  void _askHosts() {
    for (final address in _addresses) {
      if (address == null) continue;
      if (_session.hostOf(address) case final host?) {
        _ask(address, host).ignore();
      } else {
        _asked.remove(address);
      }
    }
  }

  void _askAgain() {
    if (_disposed) return;
    _asked.removeWhere(
      (_, asked) => asked.access != null && asked.access != .ready,
    );
    _askHosts();
    notifyListeners();
  }

  Future<void> _unlinkForgotten() async {
    try {
      await _workspace.workspace.unlinkForgottenHosts();
    } on Object catch (error) {
      if (_disposed) return;
      _workspace.report(
        'Liquid could not end the access of a forgotten agent host: $error',
      );
    }
  }

  @override
  void dispose() {
    _disposed = true;
    _collect?.cancel();
    _later?.cancel();
    _workspace.starts.removeListener(_startsChanged);
    _signals.removeListener(_sessionChanged);
    _workspace.localModel.removeListener(_advance);
    known.dispose();
    _shared.dispose();
    asking.dispose();
    super.dispose();
  }

  void _sessionChanged() {
    if (_disposed) return;
    final before = _addresses;
    _addresses = _session.hostAddresses.toSet();
    if (_addresses.containsAll(before)) {
      _askHosts();
    } else {
      unawaited(_unlinkForgotten().whenComplete(_askAgain));
    }
    _shared.look();
    _tell();
    notifyListeners();
    _advance();
  }

  void _startsChanged() {
    _settling.retainAll([
      for (final start in _starts)
        if (start.state == .asked) start.id,
    ]);
    if (_unconfirmed.isNotEmpty) {
      _collect?.cancel();
      _collect = Timer(burst, _confirm);
    }
    for (final start in _starts) {
      final place = _placeOf(start);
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
        start.state == .asked &&
        !start.outside &&
        !_settling.contains(start.id),
  );

  static List<BridgeStart> _byThread(Iterable<BridgeStart> starts) {
    final threads = <String, List<BridgeStart>>{};
    for (final start in starts) {
      (threads[start.together ?? start.id] ??= []).add(start);
    }
    return [for (final rows in threads.values) ...rows];
  }

  void _confirm() {
    if (_disposed || asking.value != null) return;
    final starts = _byThread(_unconfirmed);
    if (starts.length > askAbove ||
        starts.any((start) => _unsaved.contains(start.id))) {
      asking.value = ManyRows(starts, (count) => _assign(starts, count));
    } else {
      _settle(starts);
    }
  }

  void _assign(List<BridgeStart> starts, int count) {
    asking.value = null;
    _settle(starts.take(count), declined: starts.skip(count));
    _confirm();
  }

  void _settle(
    Iterable<BridgeStart> confirmed, {
    Iterable<BridgeStart> declined = const [],
  }) {
    final ids = [for (final start in confirmed.followedBy(declined)) start.id];
    if (ids.isEmpty) return;
    _settling.addAll(ids);
    unawaited(() async {
      try {
        await _workspace.workspace.confirmStarts(
          confirmed: [for (final start in confirmed) start.id],
          declined: [for (final start in declined) start.id],
        );
        _unsaved.removeAll(ids);
      } on Object catch (error) {
        if (_disposed) return;
        _settling.removeAll(ids);
        if (declined.isNotEmpty) _unsaved.addAll(ids);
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

  Iterable<BridgeStart> startsWith(BridgeStart start) =>
      _starts.where((other) => goesWith(start, other));

  bool _waitsForOthers(BridgeStart start) =>
      start.together != null &&
      (start.gathers && _workspace.localModel.works ||
          _starts.any(
            (other) =>
                other.together == start.together &&
                other.thread == start.thread &&
                switch (start.state) {
                  .ready => other.state == .asked,
                  .canceled => other.state == .ready || other.state == .sending,
                  _ => false,
                },
          ));

  void _advance() {
    if (_disposed) return;
    for (final start in _starts) {
      if (start.state == .asked ||
          start.state == .refused ||
          _reached(start.to.host, start) == null ||
          start.together != null && startsWith(start).first.id != start.id ||
          _waitsForOthers(start) ||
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
      _askHosts();
      _confirm();
      _advance();
    });
  }

  Future<void> _handle(BridgeStart asked) async {
    if (_disposed) return;
    try {
      final failed = await _unanswered(asked.to.host);
      final starts = await _workspace.workspace.starts();
      final start = starts.where((known) => known.id == asked.id).firstOrNull;
      if (start == null) return;
      final group = [
        for (final known in starts)
          if (goesWith(start, known)) known,
      ];
      final at = _reached(start.to.host, start);
      if (at == null || _disposed) return;
      if (at.address case final address?) {
        if (failed[address] case final error?) throw error;
        await _ask(address, at.host);
      }
      switch (start.state) {
        case .ready || .sending:
          await _begin(group, start, at.host);
        case .canceled:
          await _withdraw(group, at.host, start.thread!);
        case .asked || .refused:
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

  Future<void> _begin(
    List<BridgeStart> group,
    BridgeStart start,
    HostBackend host,
  ) async {
    if (start.thread case final sent?) {
      final bool taken;
      try {
        taken = await _taken(host, sent, start.id);
      } on Object {
        return _tryLater();
      }
      if (taken) {
        if (start.state == .ready &&
            !await _workspace.workspace.sendStarts(
              starts: [for (final start in group) start.id],
              thread: sent,
              over: host.pairing,
            )) {
          return;
        }
        return _accept(group, host, sent);
      }
      if (start.state == .sending &&
          !await _workspace.workspace.unsendStart(
            start: start.id,
            thread: sent,
          )) {
        return;
      }
    }
    final order = await _workspace.workspace.startOrder(
      start: start.id,
      over: host.pairing,
    );
    if (order == null) return;
    if (order.stale case final reason? when start.row == null) {
      if (await _workspace.workspace.dropStart(start: start.id)) {
        _session.notify(
          .warning,
          '${start.to.agent!.name} was not asked: $reason.',
        );
      }
      return;
    }
    if (order.left.isNotEmpty) {
      await _leaveOut(start, order.left);
      if (order.rows.isEmpty) return;
      if (!order.rows.any((row) => row.start == start.id)) return;
    }
    if (start.together != null && await _leaveOutBusy(order, host)) {
      return _handle(start);
    }
    final _Target target;
    try {
      target = await _targetOf(start, order, host);
    } on _Refusal catch (refusal) {
      return _refuse(group, host, refusal.reason);
    } on Object catch (error) {
      if (!_connects(start.to.host, host)) return;
      return _refuse(group, host, '$error');
    }
    if (target.busy) {
      if (!await _workspace.workspace.dropStart(start: start.id)) return;
      return _tellBusy(start.to.agent, order.title, order.previous!);
    }
    final going = order.rows.isEmpty
        ? [start]
        : [
            for (final row in order.rows)
              ...group.where((start) => start.id == row.start),
          ];
    final sends = await _workspace.workspace.sendStarts(
      starts: [for (final start in going) start.id],
      thread: target.thread,
      over: host.pairing,
    );
    if (!sends) return start.together == null ? null : _handle(start);
    try {
      await target.send(order.message);
    } on Object catch (error) {
      final bool taken;
      try {
        taken = await _taken(host, target.thread, start.id);
      } on Object {
        return _tryLater();
      }
      if (!taken) return _refuse(going, host, '$error', thread: target.thread);
    }
    if (target.before case final before?) _before[start.id] = before;
    await _accept(going, host, target.thread);
  }

  Future<void> _leaveOut(BridgeStart start, List<BridgeLeftRow> left) async {
    final gone = <BridgeLeftRow>[];
    for (final row in left) {
      if (await _workspace.workspace.dropStart(start: row.start)) gone.add(row);
    }
    if (gone.isEmpty) return;
    final reasons = <String, List<String>>{};
    for (final row in gone) {
      (reasons[row.reason] ??= []).add('“${titled(row.title)}”');
    }
    for (final MapEntry(key: reason, value: titles) in reasons.entries) {
      _session.notify(
        .warning,
        '“${start.row!.name}” did not assign ${_named(titles)}: $reason.',
      );
    }
  }

  static String _named(List<String> titles) => titles.length <= 3
      ? titles.join(', ')
      : '${titles.take(2).join(', ')} and ${titles.length - 2} more';

  Future<bool> _leaveOutBusy(BridgeOrder order, HostBackend host) async {
    final held = {
      for (final row in order.rows)
        if (row.previous case final worker? when worker.agent == null)
          row: worker,
    };
    if (held.isEmpty) return false;
    final listed = {
      for (final entry in await host.threads()) entry.thread.id: entry.thread,
    };
    var left = false;
    for (final MapEntry(key: row, value: worker) in held.entries) {
      if (listed[worker.thread] case final thread? when _occupied(thread)) {
        left |= await _workspace.workspace.dropStart(start: row.start);
        _tellBusy(null, row.title, worker);
      }
    }
    return left;
  }

  void _tellBusy(
    BridgeNamedAgent? agent,
    String title,
    BridgeWorker worker,
  ) => _session.notify(
    .info,
    '${agent?.name ?? 'An agent'} is already working on “${titled(title)}”.',
    open: () => unawaited(openWorker(worker)),
    openLabel: 'Open thread',
  );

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
      .running => session.stop(),
      .queued => session.cancelQueued(turn.number),
      _ => Future.value(),
    },
  );

  static bool _goesOn(BridgeTurn? turn) => switch (turn?.status) {
    .queued || .running => true,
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
        before: null,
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
    final alone = start.together == null;
    final earlier = alone ? known(previous?.thread) : null;
    final busy = earlier != null && _occupied(earlier.thread);
    if (earlier != null &&
        !earlier.thread.archived &&
        (busy || !order.fresh && !previous!.shared)) {
      return (
        thread: earlier.thread.id,
        busy: busy,
        before: earlier.thread.updatedMs,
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
      before: null,
      send: (message) => _startNew(host, thread, order, wanted, message),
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
    BridgeOrder order,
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
      title: order.title.isEmpty ? null : order.title,
      base: base,
      permissions: wanted.permissions,
      passesCalls: order.calls,
    );
    started.close();
  }

  Future<void> _accept(
    List<BridgeStart> group,
    HostBackend host,
    String thread,
  ) async {
    BridgeRan? ran;
    var accepted = false;
    for (final start in group) {
      if (start.comment != null) {
        accepted = await _workspace.workspace.acceptMention(start: start.id);
      } else {
        ran = await _workspace.edited(
          _workspace.workspace.acceptStart(start: start.id, over: host.pairing),
        );
        accepted = ran != null;
      }
      if (accepted) break;
    }
    if (_disposed) return;
    if (!accepted) return _withdraw(group, host, thread);
    BridgeWorker workerOf(BridgeStart start) => BridgeWorker(
      host: start.to.host,
      hostName: start.to.hostName,
      thread: thread,
      agent: start.to.agent,
      assignment: start.id,
      shared: group.length > 1,
      rows: group.length,
    );
    for (final start in group) {
      _followed[_placeOf(start)] = (
        worker: workerOf(start),
        title: start.title,
        assignment: start.id,
        news: .nothing,
      );
    }
    if (ran?.action case final action?) {
      _runs[action] = (
        places: [for (final start in group) _placeOf(start)],
        worker: workerOf(group.first),
        title: _titleOf(group),
      );
    }
    if (ran != null) _workspace.ran([ran]);
    unawaited(
      _session.loadThreads().whenComplete(() => _shared.look(again: true)),
    );
  }

  static String _titleOf(List<BridgeStart> group) =>
      andMore(titled(group.first.title), group.length);

  Future<void> _withdraw(
    List<BridgeStart> group,
    HostBackend host,
    String thread,
  ) async {
    final start = group.first;
    final BridgeTurn? turn;
    try {
      turn = await _halt(host, thread, start.id);
    } on Object {
      return _tryLater();
    }
    for (final start in group) {
      await _workspace.workspace.dropStart(start: start.id);
    }
    if (_disposed || turn == null) return;
    _session.notify(
      .info,
      '${start.to.agent?.name ?? 'An agent'} had already taken '
      '“${_titleOf(group)}” and ${_goesOn(turn) ? 'was stopped' : 'ended'}.'
      '${switch (group) {
        [BridgeStart(row: null), ...] => '',
        [_] => ' The row was not changed.',
        _ => ' The rows were not changed.',
      }}',
    );
  }

  Future<void> _refuse(
    List<BridgeStart> group,
    HostBackend host,
    String reason, {
    String? thread,
  }) async {
    final told = reason.replaceFirst(RegExp(r'\.+$'), '');
    BridgeStart? refused;
    for (final start in group) {
      if (await _workspace.workspace.refuseStart(
        start: start.id,
        reason: told,
      )) {
        refused = start;
        break;
      }
    }
    if (_disposed) return;
    if (refused == null) {
      if (thread != null) await _withdraw(group, host, thread);
      return;
    }
    final start = refused;
    _session.notify(
      .error,
      switch (start.row) {
        final row? => '“${row.name}” did not run: $told. Nothing was changed.',
        null => '${start.to.agent!.name} was not asked: $told.',
      },
      open: () => retry(start),
      openLabel: 'Try again',
    );
  }

  void retry(BridgeStart start) => unawaited(
    _changed(() => _workspace.workspace.retryStart(start: start.id)),
  );

  void dismiss(BridgeStart start) => unawaited(
    _changed(
      () => start.state == .canceled
          ? _workspace.workspace.dropStart(start: start.id)
          : _workspace.workspace.cancelStart(start: start.id),
    ),
  );

  Future<void> cancel(BridgeStart start) async {
    if (await _changed(
      () => _workspace.workspace.cancelStart(start: start.id),
    )) {
      return;
    }
    if (_disposed ||
        _followed[_placeOf(start)]?.worker?.assignment != start.id) {
      return;
    }
    _session.notify(
      .info,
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
    final told = <(String, String)>{};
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
      if (known.news == null || news == .nothing) continue;
      final worker = known.worker;
      final shared = worker != null && worker.shared && work.start == null;
      if (shared && !told.add((worker.host, worker.thread))) continue;
      final title = andMore(titled(known.title), shared ? worker.rows : 1);
      announce?.call('“$title”: ${news.word}');
    }
  }

  RowNews? newsOf(RowWork work) => switch (work.stage) {
    .refused => .refused,
    .starting || .waiting || .canceling || .queued || .stopped => .nothing,
    .completed when work.agent != null => .completed,
    .working || .completed => switch (threadWord(_session, work.listed!)) {
      .approval => .approval,
      .input => .input,
      .failed => .failed,
      .reconnecting || .offline => null,
      .none || .woke || .done when work.stage == .completed => .completed,
      _ => .nothing,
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
        .where((start) => _placeOf(start) == (table, row))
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
                  ? .deleted
                  : .unknown
            : _linked(worker.host)
            ? .offline
            : .elsewhere,
        worker: worker,
      );
    }
    if (worker.agent != null) return _agentWork(worker, listed);
    return RowWork(
      _asBefore(worker, listed)
          ? .starting
          : listed.thread.archived
          ? .archived
          : _occupied(listed.thread)
          ? .working
          : .completed,
      worker: worker,
      listed: listed,
    );
  }

  bool _asBefore(BridgeWorker worker, HostThread listed) =>
      switch ((_before[worker.assignment], listed.thread.updatedMs)) {
        (final before?, final now?) => now <= before,
        _ => false,
      };

  RowWork _startWork(BridgeStart start, BridgeWorker? worker) => RowWork(
    switch (start.state) {
      .refused => .refused,
      .canceled => .canceling,
      .asked when start.outside => .asks,
      _ when _reached(start.to.host, start) != null => .starting,
      _ => .waiting,
    },
    start: start,
    worker: worker,
  );

  RowWork _agentWork(BridgeWorker worker, HostThread listed) {
    final turns = _turnsOf(listed);
    final turn = turns == null ? null : _turnOf(turns, worker.assignment);
    return RowWork(
      switch (turn?.status) {
        .queued => .queued,
        .running => .working,
        .completed => .completed,
        .aborted => .stopped,
        null => .unknown,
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
                      (other.status == .queued || other.status == .running),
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
        .warning,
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
      .info,
      '${worker.agent?.name ?? 'The agent'} no longer works on this, so '
      'nothing was stopped.',
      open: () => unawaited(openWorker(worker)),
      openLabel: 'Open thread',
    );
  }, 'stop the agent');

  void reverted(List<String> actions) {
    for (final action in actions) {
      final run = _runs.remove(action);
      if (run == null) continue;
      final (:places, :worker, :title) = run;
      places.forEach(_followed.remove);
      if (!(of('', '', worker)?.busy ?? false)) continue;
      _session.notify(
        .info,
        '${places.length == 1 ? 'The row is' : 'The rows are'} '
        'back as ${places.length == 1 ? 'it was' : 'they were'}. '
        '${worker.agent?.name ?? 'The agent'} still works on '
        '“$title”.',
        open: () => unawaited(stop(worker)),
        openLabel: 'Stop',
      );
    }
  }
}
