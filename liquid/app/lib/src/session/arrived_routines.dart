import 'dart:async';

import 'package:flutter/foundation.dart';

import '../format.dart';
import '../hidden_characters.dart';
import '../rust/api/agents.dart';
import '../rust/api/details.dart';
import '../rust/third_party/meta_harness_core.dart';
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
  ArrivedAnswer? _answer;
  String? _error;
  bool _starts = false;
  bool _busy = false;
  bool _done = false;
  bool _closed = false;

  HostAgent get hosted => _hosted;

  List<BridgeArrivedRoutine> get routines => _routines;

  ArrivedAnswer? get answer => _answer;

  String? get error => _error;

  bool get busy => _busy;

  bool get starting => _busy && _starts;

  bool get done => _done;

  bool get connected => identical(_state.hostOf(_hosted.address), _hosted.host);

  bool get choosable => !_busy && _answer != .unread;

  int get chosen => _chosen.length;

  bool get keepsPaused => _routines
      .where(isChosen)
      .every((arrived) => !arrived.proposed && !arrived.routine.enabled);

  (String, String)? get failure {
    final error = _error;
    if (_done || !_starts || _answer == null || error == null) return null;
    const unknown = 'Could not confirm whether these Automations started.';
    if (_answer == .unread) return (unknown, error);
    String? told(RoutineNow now, String one, [String? many]) {
      final names = [
        for (final arrived in _sent)
          if (_nowOf(arrived) == now) arrived.name,
      ];
      if (names.isEmpty) return null;
      return '${joinedWithAnd(names)} ${names.length == 1 ? one : many ?? one}.';
    }

    final on = _sent.where((arrived) => _nowOf(arrived) == .on).length;
    final gone = told(.gone, 'is no longer here', 'are no longer here');
    final changed = told(
      .changed,
      'changed on ${_state.hostNameOf(_hosted.address)}. Check with Review…, '
      'then start again',
    );
    return (
      on > 0
          ? '$on of ${plural(_sent.length, 'Automation')} started'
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

  List<String> get differences => [
    for (final arrived in _sent)
      if (_listed(arrived) case final now?) ...[
        if (now.version != arrived.version)
          '${arrived.name} changed. The current details are below.',
      ] else
        '${arrived.name} is no longer in this list.',
  ];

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
    _sent = _routines.where(isChosen).toList();
    _starts = starts;
    _busy = true;
    _answer = null;
    _error = null;
    notifyListeners();
    final choices = [
      for (final BridgeArrivedRoutine(:routine, :version) in _sent)
        ArrivedChoice(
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
      _error = '$error';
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
    _routines = now;
    if (outside == null) _thread.arrived.value = now;
    _answer = _sent.every((sent) => _listed(sent) != null)
        ? .refused
        : .unproven;
    _chosen.clear();
    _changed.clear();
    for (final sent in _sent) {
      if (_listed(sent)?.version case final version?) {
        (version == sent.version ? _chosen : _changed).add(
          sent.routine.identity,
        );
      }
    }
    _shown();
  }

  BridgeArrivedRoutine? _listed(BridgeArrivedRoutine sent) => _routines
      .where((arrived) => arrived.routine.identity == sent.routine.identity)
      .firstOrNull;

  BridgeAutomation? _managed(BridgeArrivedRoutine sent) => _thread
      .automations
      .value
      .where((routine) => routine.identity == sent.routine.identity)
      .firstOrNull;

  RoutineNow _nowOf(BridgeArrivedRoutine sent) {
    final listed = _listed(sent);
    return switch ((listed?.routine ?? _managed(sent))?.enabled) {
      null => .gone,
      true => .on,
      _ when listed != null && listed.version != sent.version => .changed,
      false => .paused,
    };
  }

  bool _settled(BridgeArrivedRoutine sent) => _starts
      ? _nowOf(sent) == .on
      : _listed(sent) == null &&
            (_managed(sent) != null ||
                _thread.changes.value.any(
                  (change) =>
                      change.held &&
                      change.routine?.identity == sent.routine.identity,
                ));

  void _shown() {
    if (_done || _busy || _answer == null || _answer == .unread) return;
    _sent.every(_settled) ? _finish() : notifyListeners();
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
    'Could not confirm whether Liquid manages these Automations';
