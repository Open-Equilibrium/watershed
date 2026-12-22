import 'dart:async';

import 'package:flutter/foundation.dart';

import '../agent_hosts/agent_hosts.dart';
import '../rust/api/agents.dart';
import '../rust/api/details.dart';
import '../rust/api/scheduled_tasks.dart';
import 'backend.dart';
import 'session_state.dart';

class HostTasks {
  HostTasks(this.address, this.host);

  final String? address;
  final HostBackend host;
  List<BridgeScheduledTask>? tasks;
  String? problem;
  StreamSubscription<Object?>? _heard;

  void _follow(VoidCallback changed) {
    unawaited(_heard?.cancel());
    problem = null;
    _heard = host.scheduledTasks().listen(
      (next) {
        tasks = next;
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

class ScheduledTasks extends ChangeNotifier {
  ScheduledTasks(this._state) {
    _hosts.addListener(_update);
    _update();
  }

  final SessionState _state;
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
    notifyListeners();
  }

  void retry(HostTasks host) {
    host._follow(notifyListeners);
    notifyListeners();
  }

  Future<void> run(HostTasks on, String id) =>
      _change(() => on.host.runScheduledTask(id));

  Future<void> setEnabled(HostTasks on, String id, {required bool enabled}) =>
      _change(() => on.host.setScheduledTaskEnabled(id, enabled: enabled));

  Future<void> setDelivery(HostTasks on, String id, BridgeDelivery delivery) =>
      _change(() => on.host.setScheduledTaskDelivery(id, delivery));

  Future<BridgeAddedRoutine?> edit(
    HostTasks on,
    String id,
    BridgeTaskEdit edit,
  ) => _state.attempt(() async {
    final webhook = await on.host.editScheduledTask(id, edit);
    return BridgeAddedRoutine(id: id, webhook: webhook);
  }, 'update the scheduled task');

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
        delivery: task.delivery ?? BridgeDelivery.queue,
        filters: task.filters ?? const [],
        signature: task.signature,
        setup: BridgeTaskSetup(
          project: task.project!,
          destination: task.destination!,
          workspace: task.workspace!,
          model: task.model!,
          permissions: task.permissions!,
        ),
      ),
    ),
    'create the scheduled task',
  );

  Future<String?> renewWebhook(HostTasks on, String id) => _state.attempt(
    () => on.host.renewTaskWebhook(id),
    'rotate the webhook URL',
  );

  Future<void> delete(HostTasks on, String id) =>
      _change(() => on.host.deleteScheduledTask(id));

  Future<void> _change(Future<void> Function() action) =>
      _state.act(action, 'update the scheduled task');

  @override
  void dispose() {
    _hosts.removeListener(_update);
    for (final known in _followed) {
      known._leave();
    }
    super.dispose();
  }
}
