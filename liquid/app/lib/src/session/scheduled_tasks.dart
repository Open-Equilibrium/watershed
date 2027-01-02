import 'dart:async';

import 'package:flutter/foundation.dart';

import '../agent_hosts/agent_hosts.dart';
import '../rust/api/agents.dart';
import '../rust/api/details.dart';
import '../rust/api/scheduled_tasks.dart';
import '../rust/third_party/meta_harness_core.dart';
import 'agents_state.dart';
import 'arrived_routines.dart';
import 'backend.dart';
import 'routine_access.dart';
import 'session_state.dart';

class HostTasks(
  final String? address,
  final String environment,
  final HostBackend host,
) {
  bool sameHost(HostTasks other) =>
      address == other.address && environment == other.environment;

  BridgeScheduledTasks? _list;
  String? problem;
  StreamSubscription<Object?>? _heard;

  String? get timeZone => _now?.timeZone;
  List<BridgeScheduledTask>? get tasks => _now?.tasks;
  List<BridgeWaitingRoutine> get waiting => _now?.waiting ?? const [];
  List<MissingRoutines> get mayMiss => _now?.mayMiss ?? const [];
  int get outside => _now?.outside ?? 0;

  BridgeScheduledTasks? get _now => problem == null ? _list : null;

  RoutineAccess accessTo(BridgeAutomation routine) {
    if (problem != null || routine.createdAt.isEmpty) return .unknown;
    final listed = tasks;
    if (listed == null) return .loading;
    return .of(
      listed
          .where((task) => task.automation.identity == routine.identity)
          .firstOrNull
          ?.setup
          ?.permissions,
    );
  }

  void _follow(VoidCallback changed) {
    problem = null;
    _list = null;
    _read(changed);
  }

  void _read(VoidCallback changed) {
    _leave();
    _heard = host.scheduledTasks().listen(
      (next) {
        problem = null;
        _list = next;
        changed();
      },
      onError: (Object error) {
        problem = messageOf(error);
        changed();
      },
    );
  }

  void _leave() => unawaited(_heard?.cancel());
}

const _updateTask = 'update the Automation';

class ScheduledTasks(final SessionState _state) extends ChangeNotifier {
  var _reading = false;

  @override
  void addListener(VoidCallback listener) {
    super.addListener(listener);
    if (_reading) return;
    _reading = true;
    _hosts.addListener(_update);
    _followHosts();
    _known = [...hosts, ...unconnected];
  }

  @override
  void removeListener(VoidCallback listener) {
    super.removeListener(listener);
    scheduleMicrotask(() {
      if (!hasListeners) _stop();
    });
  }

  void _stop() {
    if (!_reading) return;
    _reading = false;
    _hosts.removeListener(_update);
    for (final known in _followed) {
      known._leave();
    }
    _followed.clear();
  }

  HostTasks? _on(HostBackend? host) =>
      _followed.where((known) => identical(known.host, host)).firstOrNull;

  String? zoneOf(HostBackend? host) => _on(host)?.timeZone;

  RoutineAccess accessOf(HostBackend host, BridgeAutomation routine) =>
      _on(host)?.accessTo(routine) ?? .unknown;

  MissingRoutines? missingOf(HostAgent hosted) => _followed
      .where((known) => identical(known.host, hosted.host))
      .expand((known) => known.mayMiss)
      .where((missing) => missing.agent == hosted.agent.id)
      .firstOrNull;

  final _followed = <HostTasks>[];

  late final _hosts = Listenable.merge([
    _state.recent,
    _state.hostProblems,
    _state.hostPins,
  ]);

  List<HostTasks> get hosts => [
    for (final address in _state.hostAddresses)
      ..._followed.where((known) => known.address == address),
  ];

  HostTasks current(HostTasks on) =>
      _followed.where(on.sameHost).firstOrNull ??
      (throw StateError('Liquid is not connected to this agent host.'));

  List<String?> get unconnected => [
    for (final address in _state.hostAddresses)
      if (_state.hostOf(address) == null) address,
  ];

  var _known = const <Object?>[];

  void _update() {
    _followHosts();
    final known = [...hosts, ...unconnected];
    if (listEquals(known, _known)) return;
    _known = known;
    notifyListeners();
  }

  void _followHosts() {
    _followed.removeWhere((known) {
      final gone = !identical(_state.hostOf(known.address), known.host);
      if (gone) known._leave();
      return gone;
    });
    for (final address in _state.hostAddresses) {
      final host = _state.hostOf(address);
      if (host == null || _followed.any((known) => known.host == host)) {
        continue;
      }
      final known = HostTasks(address, _state.environmentOf(address)!, host);
      _followed.add(known);
      known._follow(notifyListeners);
    }
  }

  void retry(HostTasks host) {
    host._follow(notifyListeners);
    notifyListeners();
  }

  Future<T?> change<T>(
    HostBackend? host,
    BridgeAutomation task,
    Future<T> Function() change, [
    String what = _updateTask,
  ]) => _state.attempt<T?>(() async {
    try {
      return await change();
    } on Object catch (error) {
      if (host == null || !host.routineChanged(error)) rethrow;
      tellChanged(task);
      for (final known in _followed) {
        if (identical(known.host, host)) known._read(notifyListeners);
      }
      for (final SessionState(:thread) in _state.together) {
        if (identical(thread.host, host)) unawaited(thread.readAutomations());
      }
      return null;
    }
  }, what);

  void tellChanged(BridgeAutomation task) =>
      _state.notify(.warning, '“${task.title}” changed. Check it again.');

  Future<void> run(HostTasks on, BridgeAutomation task) =>
      change(on.host, task, () => on.host.runScheduledTask(task));

  Future<void> setEnabled(
    HostTasks on,
    BridgeAutomation task, {
    required bool enabled,
  }) => _onSame(
    on,
    task,
    (host) => host.setScheduledTaskEnabled(task, enabled: enabled),
  );

  Future<BridgeAddedRoutine?> edit(
    HostTasks on,
    BridgeAutomation task,
    BridgeTaskEdit edit,
  ) => _onSame(on, task, (host) async {
    final webhook = await host.editScheduledTask(task, edit);
    return BridgeAddedRoutine(id: task.id, webhook: webhook);
  });

  Future<BridgeAddedRoutine?> add(
    HostTasks on,
    String id,
    BridgeTaskEdit task,
  ) => _state.attempt(
    () => current(on).host.addScheduledTask(
      BridgeNewTask(
        id: id,
        title: task.title!,
        prompt: task.prompt!,
        schedule: task.schedule!,
        delivery: task.delivery ?? .queue,
        filters: task.filters ?? const [],
        signature: task.signature,
        setup: BridgeTaskSetup(
          project: task.project!,
          destination: task.destination!,
          workspace: task.workspace!,
          model: task.model!,
          permissions: .fullAccess,
        ),
      ),
    ),
    'create the Automation',
  );

  Future<String?> renewWebhook(HostTasks on, BridgeAutomation task) => _onSame(
    on,
    task,
    (host) => host.renewTaskWebhook(task.id),
    'rotate the webhook URL',
  );

  Future<void> delete(HostTasks on, BridgeAutomation task) =>
      _onSame(on, task, (host) => host.deleteScheduledTask(task));

  Future<T?> _onSame<T>(
    HostTasks on,
    BridgeAutomation task,
    Future<T> Function(HostBackend) run, [
    String what = _updateTask,
  ]) => _state.attempt<T?>(() {
    final live = current(on);
    final listed = live.tasks;
    if (listed == null) {
      throw StateError(
        live.problem ?? 'Wait until the Automations are loaded.',
      );
    }
    if (listed.any((now) => now.automation.identity == task.identity)) {
      return change(live.host, task, () => run(live.host), what);
    }
    tellChanged(task);
    return Future.value();
  }, what);
}
