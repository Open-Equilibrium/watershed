import 'dart:async';

import 'package:flutter/foundation.dart';

import '../format.dart';
import '../hidden_characters.dart';
import '../rust/api/agents.dart';
import '../rust/api/details.dart';
import 'agents_state.dart';
import 'session_state.dart';

typedef RoutineIdentity = ({String id, String createdAt});

extension RoutineIdentified on BridgeAutomation {
  RoutineIdentity get identity => (id: id, createdAt: createdAt);
}

extension ArrivedStart on BridgeArrivedRoutine {
  String get name => '“${escapeHidden(routine.title)}”';

  bool get timePassed =>
      routine.schedule.kind == .once &&
      switch (DateTime.tryParse(routine.schedule.runAt ?? '')) {
        final DateTime at => at.isBefore(.now()),
        null => false,
      };

  bool get canStart => !proposed && !routine.enabled && !timePassed;

  bool get waits => starts && canStart;
}

enum RoutineNow() {
  on,
  paused,
  changed,
  gone,
}

enum ArrivedAnswer() {
  refused,
  unproven,
  unread,
}

class ArrivedReview(
  final SessionState _state,
  var HostAgent _hosted, {
  final List<BridgeArrivedRoutine>? outside,
}) extends ChangeNotifier {
  this
    : _thread = _state.thread,
      _routines = outside ?? _state.thread.arrived.value {
    _state.agents.list.addListener(_agentsChanged);
    _managedShown.addListener(_shown);
  }

  final ThreadSession _thread;
  late final _managedShown = Listenable.merge([
    _thread.automations,
    _thread.changes,
  ]);
  List<BridgeArrivedRoutine> _routines;
  List<BridgeArrivedRoutine> _sent = const [];
  final _chosen = <RoutineIdentity>{};
  final _changed = <RoutineIdentity>{};
  final _now = <RoutineIdentity, RoutineNow>{};
  List<String> _differences = const [];
  ArrivedAnswer? _answer;
  String? _error;
  bool _starts = false;
  bool _busy = false;
  bool _done = false;
  bool _closed = false;

  HostAgent get hosted => _hosted;

  List<BridgeArrivedRoutine> get routines => _routines;

  List<String> get differences => _differences;

  ArrivedAnswer? get answer => _answer;

  String? get error => _error;

  bool get starting => _busy && _starts;

  (String, String)? get failure {
    final error = _error;
    if (_done || _answer == null || error == null) return null;
    const unknown = 'Could not confirm whether these routines started.';
    if (_answer == .unread) return (unknown, error);
    String? told(RoutineNow now, String one, [String? many]) {
      final names = [
        for (final arrived in _sent)
          if (_now[arrived.routine.identity] == now) arrived.name,
      ];
      if (names.isEmpty) return null;
      return '${joinedWithAnd(names)} '
          '${names.length == 1 ? one : many ?? one}.';
    }

    final on = _now.values.where((now) => now == .on).length;
    final gone = told(.gone, 'is no longer here', 'are no longer here');
    final changed = told(
      .changed,
      'changed on ${_state.hostNameOf(_hosted.address)}. Check with Review…, '
      'then start again',
    );
    return (
      on > 0
          ? '$on of ${plural(_sent.length, 'routine')} started'
          : gone == null
          ? 'Nothing was started'
          : unknown,
      [
        ?told(.on, 'is on', 'are on'),
        ?told(.paused, 'is still paused', 'are still paused'),
        ?gone,
        ?changed,
        if (changed == null) error,
      ].join(' '),
    );
  }

  bool get busy => _busy;

  bool get done => _done;

  bool get connected => identical(_state.hostOf(_hosted.address), _hosted.host);

  bool get choosable => !_busy && _answer != .unread;

  int get chosen => _chosen.length;

  bool get keepsPaused => _routines
      .where(isChosen)
      .every((arrived) => !arrived.proposed && !arrived.routine.enabled);

  bool isChosen(BridgeArrivedRoutine arrived) =>
      _chosen.contains(arrived.routine.identity);

  bool hasChanged(BridgeArrivedRoutine arrived) =>
      _changed.contains(arrived.routine.identity);

  void choose(BridgeArrivedRoutine arrived, bool chosen) {
    final identity = arrived.routine.identity;
    if (chosen) {
      _chosen.add(identity);
      _changed.remove(identity);
    } else {
      _chosen.remove(identity);
    }
    notifyListeners();
  }

  Future<void> manage() => _send(starts: false);

  Future<void> start() => _send(starts: true);

  Future<void> _send({required bool starts}) async {
    _starts = starts;
    _error = null;
    _sent = [
      for (final arrived in _routines)
        if (isChosen(arrived)) arrived,
    ];
    _busy = true;
    _answer = null;
    notifyListeners();
    final choices = [
      for (final BridgeArrivedRoutine(:routine, :version) in _sent)
        BridgeArrivedChoice(
          id: routine.id,
          createdAt: routine.createdAt,
          version: version,
        ),
    ];
    try {
      final BridgeAgent(:id) = _hosted.agent;
      await (starts
          ? _hosted.host.agentStartRoutines(id, choices)
          : _hosted.host.agentConfirmRoutines(
              id,
              choices,
              outside: outside != null,
            ));
    } on Object catch (error) {
      if (starts) _error = '$error';
      if (!_closed) return _compare();
      _state.notify(.error, '$unprovenArrival.');
      return;
    }
    _finish();
  }

  void _finish() {
    _done = true;
    _busy = false;
    unawaited(_thread.readArrivedRoutines());
    unawaited(_thread.readAgentChanges());
    if (!_closed) notifyListeners();
  }

  Future<void> _compare() async {
    _busy = true;
    notifyListeners();
    List<BridgeArrivedRoutine>? now;
    if (connected) {
      try {
        now = await _hosted.host.agentArrivedRoutines(
          _hosted.agent.id,
          outside: outside != null,
        );
        await _thread.readAgentChanges();
      } on Object catch (_) {}
    }
    if (_closed) return;
    _busy = false;
    if (now == null) {
      _answer = .unread;
      return notifyListeners();
    }
    _settle(now);
  }

  RoutineNow _nowOf(BridgeArrivedRoutine sent, List<BridgeArrivedRoutine> now) {
    final identity = sent.routine.identity;
    final found = now
        .where((arrived) => arrived.routine.identity == identity)
        .firstOrNull;
    final managed = _thread.automations.value
        .where((routine) => routine.identity == identity)
        .firstOrNull;
    return switch ((found?.routine ?? managed)?.enabled) {
      null => .gone,
      true => .on,
      _ when found != null && found.version != sent.version => .changed,
      false => .paused,
    };
  }

  void _settleStart(List<BridgeArrivedRoutine> now) {
    _now
      ..clear()
      ..addAll({
        for (final arrived in _sent)
          arrived.routine.identity: _nowOf(arrived, now),
      });
    if (_now.values.every((now) => now == .on)) return _finish();
    _answer = .refused;
    _routines = _thread.arrived.value = now;
    notifyListeners();
  }

  void _settle(List<BridgeArrivedRoutine> now) {
    if (_starts) return _settleStart(now);
    final versions = {
      for (final arrived in now) arrived.routine.identity: arrived.version,
    };
    final left = [
      for (final arrived in _sent)
        if (versions.containsKey(arrived.routine.identity)) arrived,
    ];
    if (left.isEmpty && _sent.every(_managed)) return _finish();
    _answer = left.length < _sent.length ? .unproven : .refused;
    _differences = [
      for (final arrived in _sent)
        ?switch (versions[arrived.routine.identity]) {
          null => '${arrived.name} is no longer in this list.',
          final version when version != arrived.version =>
            '${arrived.name} changed. The current details are below.',
          _ => null,
        },
    ];
    _changed
      ..clear()
      ..addAll([
        for (final BridgeArrivedRoutine(:routine, :version) in left)
          if (versions[routine.identity] != version) routine.identity,
      ]);
    _chosen
      ..clear()
      ..addAll([for (final arrived in left) arrived.routine.identity])
      ..removeAll(_changed);
    _routines = now;
    if (outside == null) _thread.arrived.value = now;
    notifyListeners();
  }

  bool _managed(BridgeArrivedRoutine arrived) {
    final identity = arrived.routine.identity;
    return _thread.automations.value.any((task) => task.identity == identity) ||
        _thread.changes.value.any(
          (change) => change.held && change.routine?.identity == identity,
        );
  }

  void _shown() {
    if (_starts && _answer == .refused && !_done) {
      return _settleStart(_routines);
    }
    if (_answer == .unproven && !_done && _sent.every(_managed)) _finish();
  }

  void _agentsChanged() {
    final now = _state.agents.list.value
        .where(
          (other) =>
              other.address == _hosted.address &&
              other.agent.id == _hosted.agent.id,
        )
        .firstOrNull;
    if (now == null) return;
    _hosted = now;
    if (_answer == .unread && !_busy) unawaited(_compare());
  }

  @override
  void dispose() {
    _closed = true;
    _state.agents.list.removeListener(_agentsChanged);
    _managedShown.removeListener(_shown);
    super.dispose();
  }
}

const unprovenArrival =
    'Could not confirm whether Liquid manages these routines';
