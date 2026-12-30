import 'dart:async';

import 'package:flutter/foundation.dart';

import '../rust/api/routine_requests.dart';
import '../session/agents_state.dart';
import '../session/backend.dart';
import '../session/session_state.dart';
import '../workspace/host_names.dart';
import '../workspace/workspace_state.dart';
import 'card_automations.dart' show readsMoment, scheduleLabel;

const routineCheck = Duration(seconds: 30);
const routineAnswer = Duration(seconds: 30);

enum RoutineStep() {
  adding,
  checking,
  declining,
  closing,
}

typedef SettledRoutine = ({ThreadKey thread, String text, bool added});

typedef _Told = ({
  int turn,
  RoutineStep? step,
  HostBackend? host,
  BridgeRoutineStanding? standing,
  BridgeRoutineOutcome? outcome,
});

typedef _Call = (HostBackend? host, String what);

const _untold = (
  turn: 0,
  step: null,
  host: null,
  standing: null,
  outcome: null,
);

const _notSent = 'Could not add the routine. Nothing was sent.';

extension RoutineRequestText on BridgeRoutineRequest {
  ThreadKey get key => (environment: host, thread: thread);

  String get times => scheduleLabel(schedule);

  bool get once => schedule.kind == .once;

  bool get readable => !once || readsMoment(schedule.runAt);
}

class RoutineRequests(
  final SessionState _state,
  final WorkspaceState _workspace,
) {
  this {
    _sources.addListener(_changed);
    _changed();
  }

  final settled = ValueNotifier<Map<String, SettledRoutine>>(const {});
  final _told = ValueNotifier<Map<String, _Told>>(const {});

  late final _sources = Listenable.merge([
    _workspace.agentWork.routines,
    _state.agents.list,
    _state.hostProblems,
  ]);

  late final changes = Listenable.merge([_sources, _told, settled]);

  Timer? _timer;
  final _asking = <_Call, bool>{};
  final _named = <String>{};
  final _checks = Expando<Future<void>>();
  final _acting = <_Call, Future<void>>{};
  final _adding = <String>{};
  final _failedAdds = <String>{};
  final _limits = <Timer>{};
  var _turned = Completer<void>();
  bool _closed = false;

  List<BridgeRoutineRequest> get open => _workspace.agentWork.routines.value;

  void dispose() {
    _closed = true;
    _timer?.cancel();
    for (final limit in _limits) {
      limit.cancel();
    }
    _turn();
    _sources.removeListener(_changed);
    settled.dispose();
    _told.dispose();
  }

  RoutineStep? stepOf(BridgeRoutineRequest request) => _of(request).step;

  BridgeRoutineOutcome? outcomeOf(BridgeRoutineRequest request) =>
      connected(request) && _live(request) ? _of(request).outcome : null;

  bool connected(BridgeRoutineRequest request) => _hostOf(request) != null;

  BridgeRoutineStanding? standingOf(BridgeRoutineRequest request) =>
      _live(request) ? _of(request).standing : null;

  HostAgent? agentOf(BridgeRoutineRequest request) => _state.agents.on(
    _hostOf(request),
    (agent) => agent.thread == request.thread,
  );

  bool mayAdd(BridgeRoutineRequest request) =>
      connected(request) &&
      request.readable &&
      standingOf(request) == .ready &&
      agentOf(request)?.restricted == false &&
      !_adding.contains(request.id);

  bool _live(BridgeRoutineRequest request) =>
      identical(_of(request).host, _hostOf(request));

  String hostNameOf(BridgeRoutineRequest request) {
    final at = _state.hostAddresses.where(
      (address) => _state.lastAnsweredAt(address, request.host),
    );
    return at.isEmpty ? hostAskedFor(request) : _state.hostNameOf(at.first);
  }

  String hostAskedFor(BridgeRoutineRequest request) {
    final linked = _workspace.agentWork.knownHosts.value.linked;
    final known = linked.where((host) => host.id == request.host).firstOrNull;
    return _workspace.hostShown(request.host, known?.name ?? '');
  }

  Future<void> add(BridgeRoutineRequest request) => _take(
    request,
    .adding,
    (host) => host!.addRoutine(_workspace.workspace, request.id),
  );

  Future<void> check(BridgeRoutineRequest request) => _take(
    request,
    .checking,
    (host) => _inTurn(
      host!,
      () => host.checkRoutine(_workspace.workspace, request.id),
    ),
  );

  Future<void> decline(BridgeRoutineRequest request) => _take(
    request,
    .declining,
    (host) =>
        host?.declineRoutine(_workspace.workspace, request.id) ??
        _workspace.workspace.declineRequestedRoutine(id: request.id),
  );

  Future<void> keep(BridgeRoutineRequest request) => _take(
    request,
    .closing,
    (host) => host!.leaveRoutine(_workspace.workspace, request.id),
  );

  HostBackend? _hostOf(BridgeRoutineRequest request) =>
      _state.hostIn(request.host)?.host;

  _Told _of(BridgeRoutineRequest request) => _told.value[request.id] ?? _untold;

  void _tell(BridgeRoutineRequest request, _Told told) =>
      _told.value = {..._told.value, request.id: told};

  void _turn() {
    final turned = _turned;
    _turned = .new();
    turned.complete();
  }

  void _changed() {
    _turn();
    final ids = {for (final request in open) request.id};
    if (_told.value.keys.any((id) => !ids.contains(id))) {
      _told.value = {
        for (final MapEntry(:key, :value) in _told.value.entries)
          if (ids.contains(key)) key: value,
      };
    }
    if (ids.isEmpty) {
      _timer?.cancel();
      _timer = null;
      return;
    }
    _timer ??= .periodic(routineCheck, (_) {
      _turn();
      _named.clear();
      _check();
    });
    _check();
  }

  BridgeRoutineRequest? _now(BridgeRoutineRequest request) =>
      open.where((known) => known.id == request.id).firstOrNull;

  Future<bool> _inTime(Future<void> answer) {
    final known = Completer<bool>();
    late final Timer limit;
    void tell({required bool answered}) {
      if (known.isCompleted) return;
      limit.cancel();
      _limits.remove(limit);
      known.complete(answered);
    }

    _limits.add(limit = .new(routineAnswer, () => tell(answered: false)));
    answer
        .then((_) {}, onError: (_) {})
        .whenComplete(() => tell(answered: true))
        .ignore();
    return known.future;
  }

  void _check() {
    for (final environment in {for (final request in open) request.host}) {
      final host = _state.hostIn(environment)?.host;
      unawaited(_alone((host, environment), () => _round(environment, host)));
    }
  }

  Future<void> _round(String environment, HostBackend? host) async {
    final asked = open.where((request) => request.host == environment).toList();
    if (host != null && asked.any((request) => !request.unsettled)) {
      await _inTurn(host, () => _expire(environment, host));
    }
    for (final request in asked) {
      Future<void> look() async {
        if (_now(request) case final now?) await _look(host, now);
      }

      await (host == null ? look() : _inTurn(host, look));
    }
    final unsure = asked.any(
      (request) =>
          standingOf(request) == .ready &&
          agentOf(request)?.restricted != false,
    );
    if (host == null || !unsure || !_named.add(environment)) return;
    await _inTurn(host, () async {
      if (_state.hostIn(environment) case (:final address, host: _)) {
        await _state.agents.loadOf(address);
      }
    });
  }

  Future<T> _inTurn<T>(HostBackend host, Future<T> Function() check) {
    final before = _checks[host] ?? Future.value();
    final answer = before.then((_) => check());
    _checks[host] = answer.then((_) {}, onError: (_) {});
    return answer;
  }

  Future<void> _alone(_Call call, Future<void> Function() ask) async {
    if (_asking.containsKey(call)) {
      _asking[call] = true;
      return;
    }
    do {
      _asking[call] = false;
      await ask();
    } while (_asking[call]! && !_closed);
    _asking.remove(call);
  }

  Future<void> _expire(String environment, HostBackend host) async {
    if (!identical(_state.hostIn(environment)?.host, host)) return;
    final List<String> expired;
    try {
      expired = await host.expireRoutines(_workspace.workspace);
    } on Object {
      return;
    }
    if (_closed || expired.isEmpty) return;
    for (final request in open) {
      if (expired.contains(request.id)) {
        _settle(request, 'Expired · ${request.title} · ${request.times}');
      }
    }
    await _reread();
  }

  Future<void> _look(HostBackend? host, BridgeRoutineRequest request) async {
    final before = _of(request);
    if (before.step != null || !identical(_hostOf(request), host)) return;
    BridgeRoutineStanding? standing;
    BridgeRoutineOutcome? outcome;
    try {
      if (host != null && request.unsettled) {
        outcome = await host.checkRoutine(_workspace.workspace, request.id);
      }
      if (outcome == null || outcome == .notThere) {
        standing = await _standing(host, request);
      }
    } on Object {
      outcome ??= identical(before.host, host) ? before.outcome : null;
    }
    if (_closed || _of(request).turn != before.turn) return;
    if (outcome != null && _now(request) != null && _ended(request, outcome)) {
      await _reread();
      return;
    }
    if (!identical(_hostOf(request), host)) return;
    _tell(request, (
      turn: before.turn,
      step: null,
      host: host,
      standing: standing,
      outcome: outcome,
    ));
    if (standing != null &&
        standing != .unresolved &&
        _failedAdds.remove(request.id)) {
      _state.notify(.error, _notSent);
    }
  }

  void _late(BridgeRoutineRequest request, BridgeRoutineOutcome known) {
    if (_closed || settled.value.containsKey(request.id)) return;
    if (_ended(request, known)) unawaited(_reread());
  }

  Future<BridgeRoutineStanding> _standing(
    HostBackend? host,
    BridgeRoutineRequest request,
  ) =>
      host?.routineStanding(_workspace.workspace, request.id) ??
      _workspace.workspace.routineRequestStanding(id: request.id);

  Future<void> _free(_Call call) async {
    var busy = _acting[call];
    while (busy != null) {
      if (!await _inTime(busy)) throw TimeoutException(null, routineAnswer);
      busy = _acting[call];
    }
  }

  void _hold(_Call call, RoutineStep step, Future<void> answer) {
    if (step == .adding) _adding.add(call.$2);
    _acting[call] = answer.then((_) {}, onError: (_) {}).whenComplete(() {
      _acting.remove(call);
      if (step != .adding) return;
      _adding.remove(call.$2);
      if (!_closed) _told.value = {..._told.value};
    });
  }

  bool _same(BridgeRoutineRequest request, HostBackend? host) =>
      switch (_now(request)) {
        final now? =>
          now.unsettled == request.unsettled &&
              now.declined == request.declined &&
              identical(_hostOf(request), host),
        null => false,
      };

  Future<BridgeRoutineOutcome?> _answered(
    BridgeRoutineRequest request,
    RoutineStep step,
    HostBackend? host,
    Future<BridgeRoutineOutcome> answer,
  ) async {
    while (!await _inTime(answer)) {
      final released =
          step == .checking ||
          await _reread() &&
              (_recorded(step, request) || !identical(_hostOf(request), host));
      if (_closed) return null;
      if (!released) continue;
      answer.then((known) => _late(request, known)).ignore();
      if (step == .checking) throw TimeoutException(null, routineAnswer);
      return null;
    }
    return answer;
  }

  bool _recorded(RoutineStep step, BridgeRoutineRequest request) =>
      switch (_now(request)) {
        null => true,
        final now => switch (step) {
          .adding => now.unsettled,
          .declining => now.declined,
          .checking || .closing => false,
        },
      };

  Future<void> _take(
    BridgeRoutineRequest request,
    RoutineStep step,
    Future<BridgeRoutineOutcome> Function(HostBackend? host) run,
  ) async {
    final before = _of(request);
    final host = _hostOf(request);
    if (before.step != null) return;
    if (host == null && step != .declining) return;
    if (step == .adding && !mayAdd(request)) return;
    final turn = before.turn + 1;
    _failedAdds.remove(request.id);
    _tell(request, (
      turn: turn,
      step: step,
      host: before.host,
      standing: before.standing,
      outcome: before.outcome,
    ));
    BridgeRoutineOutcome? outcome;
    var failed = false;
    try {
      if (host != null) await _free((host, request.id));
      if (_closed) return;
      if (!_same(request, host) || step == .adding && !mayAdd(request)) {
        _tell(request, (
          turn: turn,
          step: null,
          host: before.host,
          standing: before.standing,
          outcome: before.outcome,
        ));
        _check();
        return;
      }
      final answer = run(host);
      if (host != null) _hold((host, request.id), step, answer);
      outcome = await _answered(request, step, host, answer);
    } on Object {
      failed = true;
      if (step == .checking || step == .closing) outcome = before.outcome;
    }
    if (_closed) return;
    final ended = outcome != null && _ended(request, outcome);
    var fresh = await _reread();
    if (failed && !_closed) _failed(request, step, read: fresh);
    while (!ended && !fresh && !_closed) {
      await _turned.future;
      if (!_closed) fresh = await _reread();
    }
    if (_closed) return;
    final now = _now(request);
    if (!ended && now != null) {
      _tell(now, (
        turn: turn,
        step: null,
        host: host,
        standing: null,
        outcome: outcome,
      ));
      _check();
    }
  }

  void _failed(
    BridgeRoutineRequest request,
    RoutineStep step, {
    required bool read,
  }) {
    final now = read ? _now(request) : null;
    if (step == .adding && (now?.unsettled ?? false)) {
      _failedAdds.add(request.id);
    }
    final what = switch (step) {
      .checking => 'Could not check the routine.',
      .adding => switch (now?.unsettled) {
        null => 'Could not confirm whether the routine was added.',
        true => null,
        false => _notSent,
      },
      .declining => switch (now?.declined) {
        null => 'Could not confirm whether the request was declined.',
        true => null,
        false => 'Could not decline the routine. The request is still open.',
      },
      .closing when now == null =>
        'Could not confirm whether the request was closed.',
      .closing => 'Could not close the request. It is still open.',
    };
    if (what != null) _state.notify(.error, what);
  }

  bool _ended(BridgeRoutineRequest request, BridgeRoutineOutcome outcome) {
    final BridgeRoutineRequest(:title, :times) = request;
    final gone = switch (_of(request).outcome) {
      .untraced || .removed => true,
      _ => !request.unsettled,
    };
    switch (outcome) {
      case .added:
        _settle(request, 'Routine added: $title · $times', added: true);
      case .declined when gone:
        _settle(request, 'Declined · $title · $times');
      case .declined:
        _settle(
          request,
          'Declined · $title · $times · not on ${hostNameOf(request)}',
        );
      case .left:
        final close = request.once && gone;
        _settle(request, '${close ? 'Request closed' : 'Kept as is'} · $title');
      default:
        return false;
    }
    return true;
  }

  void _settle(
    BridgeRoutineRequest request,
    String text, {
    bool added = false,
  }) => settled.value = {
    ...settled.value,
    request.id: (thread: request.key, text: text, added: added),
  };

  Future<bool> _reread() async {
    try {
      await _workspace.agentWork.readRoutines();
      if (!_closed) _workspace.readSucceeded();
      return true;
    } on Object catch (error) {
      if (!_closed) _workspace.readFailed(error);
      return false;
    }
  }
}
