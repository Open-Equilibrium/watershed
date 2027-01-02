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

enum RoutineStep() {
  adding,
  checking,
  declining,
  closing,
}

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

extension RoutineRequestText on BridgeRoutineRequest {
  ThreadKey get key => (environment: host, thread: thread);

  bool get once => schedule?.kind == .once;

  bool get readable => !damaged && (!once || readsMoment(schedule?.runAt));
}

class RoutineRequests(
  final SessionState _state,
  final WorkspaceState _workspace,
) {
  this {
    _sources.addListener(_changed);
    _changed();
  }

  final _told = ValueNotifier<Map<String, _Told>>(const {});

  late final _sources = Listenable.merge([
    _workspace.agentWork.routines,
    _state.agents.list,
    _state.hostProblems,
  ]);

  late final changes = Listenable.merge([_sources, _told]);

  Timer? _timer;
  final _asking = <_Call, bool>{};
  final _named = <String>{};
  bool _closed = false;

  List<BridgeRoutineRequest> get open => _workspace.agentWork.routines.value;

  void dispose() {
    _closed = true;
    _timer?.cancel();
    _sources.removeListener(_changed);
    _told.dispose();
  }

  RoutineStep? stepOf(BridgeRoutineRequest request) => _of(request).step;

  BridgeRoutineOutcome? outcomeOf(BridgeRoutineRequest request) =>
      connected(request) && _live(request) ? _of(request).outcome : null;

  String timesOf(BridgeRoutineRequest request) => request.schedule == null
      ? ''
      : scheduleLabel(
          request.schedule!,
          _state.scheduledTasks.zoneOf(_hostOf(request)),
        );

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
      agentOf(request)?.restricted == false;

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

  Future<String?> add(BridgeRoutineRequest request) => _take(
    request,
    .adding,
    (host) => host!.addRoutine(_workspace.workspace, request.id),
  );

  Future<String?> check(BridgeRoutineRequest request) => _take(
    request,
    .checking,
    (host) => host!.checkRoutine(_workspace.workspace, request.id),
  );

  Future<String?> decline(BridgeRoutineRequest request) => _take(
    request,
    .declining,
    (host) =>
        host?.declineRoutine(_workspace.workspace, request.id) ??
        _workspace.workspace.declineRequestedRoutine(id: request.id),
  );

  Future<String?> dismiss(BridgeRoutineRequest request) => _take(
    request,
    .closing,
    (_) => _workspace.workspace.dismissDamagedRoutine(id: request.id),
  );

  Future<String?> keep(BridgeRoutineRequest request) => _take(
    request,
    .closing,
    (host) => host!.leaveRoutine(_workspace.workspace, request.id),
  );

  HostBackend? _hostOf(BridgeRoutineRequest request) =>
      _state.hostIn(request.host)?.host;

  _Told _of(BridgeRoutineRequest request) => _told.value[request.id] ?? _untold;

  void _tell(BridgeRoutineRequest request, _Told told) =>
      _told.value = {..._told.value, request.id: told};

  void _changed() {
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
      _named.clear();
      _check();
    });
    _check();
  }

  BridgeRoutineRequest? _now(BridgeRoutineRequest request) =>
      open.where((known) => known.id == request.id).firstOrNull;

  void _check() {
    for (final environment in {
      for (final request in open)
        if (!request.damaged) request.host,
    }) {
      final host = _state.hostIn(environment)?.host;
      unawaited(_alone((host, environment), () => _round(environment, host)));
    }
  }

  Future<void> _round(String environment, HostBackend? host) async {
    final asked = open
        .where((request) => !request.damaged && request.host == environment)
        .toList();
    if (host != null && asked.any((request) => !request.unsettled)) {
      await _expire(environment, host);
    }
    for (final request in asked) {
      if (_now(request) case final now?) await _look(host, now);
    }
    final unsure = asked.any(
      (request) =>
          standingOf(request) == .ready &&
          agentOf(request)?.restricted != false,
    );
    if (!unsure || !_named.add(environment)) return;
    if (_state.hostIn(environment) case (:final address, host: _)) {
      await _state.agents.loadOf(address);
    }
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
        _settle(request, 'Expired · ${timesOf(request)}');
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
  }

  Future<BridgeRoutineStanding> _standing(
    HostBackend? host,
    BridgeRoutineRequest request,
  ) =>
      host?.routineStanding(_workspace.workspace, request.id) ??
      _workspace.workspace.routineRequestStanding(id: request.id);

  Future<String?> _take(
    BridgeRoutineRequest request,
    RoutineStep step,
    Future<BridgeRoutineOutcome> Function(HostBackend? host) run,
  ) async {
    final before = _of(request);
    final host = _hostOf(request);
    if (before.step != null ||
        host == null && step != .declining && !request.damaged ||
        step == .adding && !mayAdd(request)) {
      return null;
    }
    final turn = before.turn + 1;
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
      outcome = await run(host);
    } on Object {
      failed = true;
      if (step == .checking || step == .closing) outcome = before.outcome;
    }
    if (_closed) return null;
    final ended = outcome != null && _ended(request, outcome);
    final read = await _reread();
    if (_closed) return null;
    if (!ended && _now(request) != null) {
      _tell(request, (
        turn: turn,
        step: null,
        host: host,
        standing: null,
        outcome: outcome,
      ));
      _check();
    }
    return failed ? _failure(step, read ? _now(request) : null) : null;
  }

  String? _failure(RoutineStep step, BridgeRoutineRequest? now) =>
      switch (step) {
        .checking => 'Could not check the Automation.',
        .adding => switch (now?.unsettled) {
          null => 'Could not confirm whether the Automation was added.',
          true => null,
          false => 'Could not add the Automation. Nothing was sent.',
        },
        .declining => switch (now?.declined) {
          null => 'Could not confirm whether the request was declined.',
          true => null,
          false =>
            'Could not decline the Automation. The request is still open.',
        },
        .closing when now == null =>
          'Could not confirm whether the request was closed.',
        .closing => 'Could not close the request. It is still open.',
      };

  bool _ended(BridgeRoutineRequest request, BridgeRoutineOutcome outcome) {
    final times = timesOf(request);
    final gone = switch (_of(request).outcome) {
      .untraced || .removed => true,
      _ => !request.unsettled,
    };
    switch (outcome) {
      case .added:
        _settle(
          request,
          'Added on ${hostNameOf(request)}, $times',
          added: true,
        );
      case .left when request.damaged:
        _settle(request, 'Dismissed');
      case .declined when gone:
        _settle(request, 'Declined · $times');
      case .declined:
        _settle(request, 'Declined · $times · not on ${hostNameOf(request)}');
      case .left:
        final close = request.once && gone;
        _settle(request, close ? 'Request closed' : 'Kept as is');
      default:
        return false;
    }
    return true;
  }

  void _settle(
    BridgeRoutineRequest request,
    String text, {
    bool added = false,
  }) {
    final (:environment, :thread) = request.key;
    final listed = environment == '' || thread.isEmpty
        ? null
        : _state.listedThread(thread, _state.hostIn(environment!)?.host);
    _state.ended(
      'routine ${request.id}',
      request.title.isEmpty ? text : '$text · Automation “${request.title}”',
      thread: listed == null ? null : request.key,
      done: added,
    );
  }

  Future<bool> _reread() async {
    try {
      await _workspace.agentWork.readRoutines();
      if (!_closed) _workspace.readSucceeded(_workspace.agentWork.routines);
      return true;
    } on Object catch (error) {
      if (!_closed) {
        _workspace.readFailedFor(_workspace.agentWork.routines, error);
      }
      return false;
    }
  }
}
