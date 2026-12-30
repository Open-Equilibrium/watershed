import 'dart:async';

import 'package:flutter/foundation.dart';

import '../agent_hosts/agent_hosts.dart';
import '../rust/api/agents.dart';
import '../rust/api/details.dart';
import '../rust/api/scheduled_tasks.dart';
import 'agents_state.dart';
import 'arrived_routines.dart';
import 'backend.dart';
import 'routine_access.dart';
import 'session_state.dart';

class HostTasks(final String? address, final HostBackend host) {
  List<BridgeScheduledTask>? tasks;
  List<BridgeMissingRoutines> mayMiss = const [];
  String? problem;
  StreamSubscription<Object?>? _heard;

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
    tasks = null;
    mayMiss = const [];
    _read(changed);
  }

  void _read(VoidCallback changed) {
    _leave();
    _heard = host.scheduledTasks().listen(
      (next) {
        problem = null;
        tasks = next.tasks;
        mayMiss = next.mayMiss;
        changed();
      },
      onError: (Object error) {
        problem = messageOf(error);
        mayMiss = const [];
        changed();
      },
    );
  }

  void _leave() => unawaited(_heard?.cancel());
}

class ScheduledTasks(final SessionState _state) extends ChangeNotifier {
  var _reading = false;

  @override
  void addListener(VoidCallback listener) {
    super.addListener(listener);
    if (_reading) return;
    _reading = true;
    _hosts.addListener(_update);
    _followHosts();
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

  RoutineAccess accessOf(HostBackend host, BridgeAutomation routine) =>
      _followed
          .where((known) => identical(known.host, host))
          .firstOrNull
          ?.accessTo(routine) ??
      .unknown;

  BridgeMissingRoutines? missingOf(HostAgent hosted) => _followed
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

  List<String?> get unconnected => [
    for (final address in _state.hostAddresses)
      if (_state.hostOf(address) == null) address,
  ];

  void _update() {
    _followHosts();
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
      final known = HostTasks(address, host);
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
    String what = 'update the scheduled task',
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

  Future<void> run(HostTasks on, BridgeAutomation task) => change(
    on.host,
    task,
    () => on.host.runScheduledTask(task.id, task.createdAt),
  );

  Future<void> setEnabled(
    HostTasks on,
    BridgeAutomation task, {
    required bool enabled,
  }) => _onSame(
    on,
    task,
    () => change(
      on.host,
      task,
      () => on.host.setScheduledTaskEnabled(
        task.id,
        task.createdAt,
        enabled: enabled,
      ),
    ),
  );

  Future<void> setDelivery(
    HostTasks on,
    BridgeAutomation task,
    BridgeDelivery delivery,
  ) => change(
    on.host,
    task,
    () => on.host.setScheduledTaskDelivery(task.id, task.createdAt, delivery),
  );

  Future<BridgeAddedRoutine?> edit(
    HostTasks on,
    BridgeAutomation task,
    BridgeTaskEdit edit,
  ) => _onSame(
    on,
    task,
    () => change(on.host, task, () async {
      final webhook = await on.host.editScheduledTask(
        task.id,
        task.createdAt,
        edit,
      );
      return BridgeAddedRoutine(id: task.id, webhook: webhook);
    }),
  );

  Future<BridgeAddedRoutine?> add(
    HostTasks on,
    String id,
    BridgeTaskEdit task,
  ) => _state.attempt(
    () => on.host.addScheduledTask(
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
    'create the scheduled task',
  );

  Future<String?> renewWebhook(HostTasks on, BridgeAutomation task) => _onSame(
    on,
    task,
    () => _state.attempt(
      () => on.host.renewTaskWebhook(task.id),
      'rotate the webhook URL',
    ),
  );

  Future<void> delete(HostTasks on, BridgeAutomation task) => _onSame(
    on,
    task,
    () => change(
      on.host,
      task,
      () => on.host.deleteScheduledTask(task.id, task.createdAt),
    ),
  );

  Future<T?> _onSame<T>(
    HostTasks on,
    BridgeAutomation task,
    Future<T?> Function() run,
  ) async {
    final listed = on.tasks ?? const [];
    if (listed.any((now) => now.automation.identity == task.identity)) {
      return run();
    }
    tellChanged(task);
    return null;
  }
}
