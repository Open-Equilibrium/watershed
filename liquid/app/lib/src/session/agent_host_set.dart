import 'dart:async';

import 'package:flutter/foundation.dart';

import '../rust/api/handoff.dart';
import '../text.dart';
import 'backend.dart';
import 'host_notices.dart';
import 'host_pins.dart';
import 'unfinished_moves.dart';

typedef AutomationTransfer = ({String environment, String thread, String job});

class AgentHostSet(
  final void Function(String? address) _announced,
  final void Function(String? address) _threadsChanged,
) {
  final _hosts =
      <
        String?,
        ({
          HostBackend backend,
          String environment,
          List<StreamSubscription<Object?>> heard,
        })
      >{};
  final _machines = <String?, String>{};
  final _names = <String?, String>{};
  final _environments = <String?, String>{};

  final notices = HostNotices();

  final pins = HostPins();

  final unfinishedMoves = UnfinishedMoves();

  final problems = ValueNotifier<Map<String?, String>>(const {});

  HostBackend? operator [](String? address) => _hosts[address]?.backend;

  HostBackend? at(String? address, String? environment) =>
      environment == null || environment == environmentOf(address)
      ? this[address]
      : null;

  bool answers(String? address) => _hosts.containsKey(address);

  List<String?> get connected => _hosts.keys.toList();

  List<String?> get addresses =>
      pins.first({..._hosts.keys, ...problems.value.keys});

  String? environmentOf(String? address) => _hosts[address]?.environment;

  String? lastEnvironmentOf(String? address) => _environments[address];

  String? environmentAt(HostBackend host) => _hosts.values
      .where((known) => identical(known.backend, host))
      .firstOrNull
      ?.environment;

  HostBackend? inEnvironment(String? environment) => _hosts.values
      .where((known) => known.environment == environment)
      .firstOrNull
      ?.backend;

  Future<AutomationTransfer?> departedTransfer(BridgeHandoff move) async {
    final thread = move.threadId;
    if (move.state != .departed || thread == null) return null;
    return _transfer(move.environmentId, thread, move.handoffId);
  }

  Future<AutomationTransfer?> arrivedTransfer(
    String environment,
    String thread, {
    void Function(String)? onArrival,
  }) => _transfer(environment, thread, null, onArrival: onArrival);

  Future<AutomationTransfer?> _transfer(
    String environment,
    String thread,
    String? handoff, {
    void Function(String)? onArrival,
  }) async {
    final target = inEnvironment(environment);
    if (target == null) return null;
    final id = handoff ?? await target.automationTransferHandoff(thread);
    if (id == null || !identical(target, inEnvironment(environment))) {
      return null;
    }
    onArrival?.call(id);
    final job = await target.automationTransferJob(thread, id);
    if (job == null || !identical(target, inEnvironment(environment))) {
      return null;
    }
    return (environment: environment, thread: thread, job: job);
  }

  Future<BridgeAutomationTransferStatus?> transferStatus(
    AutomationTransfer transfer,
  ) async {
    final (:environment, :thread, :job) = transfer;
    final target = inEnvironment(environment);
    if (target == null) return null;
    final status = await target.automationTransferStatus(thread, job);
    return identical(target, inEnvironment(environment)) ? status : null;
  }

  String? machineOf(String? address) => _machines[address];

  bool hasName(String? address) => _names.containsKey(address);

  void setName(String? address, String name) => _names[address] = name;

  String nameOf(String? address) =>
      address == null ? thisMacName : _names[address] ?? address;

  void put(
    String? address,
    HostBackend host,
    String? machine,
    String environment,
  ) {
    close(address);
    _environments[address] = environment;
    _hosts[address] = (
      backend: host,
      environment: environment,
      heard: [
        host.agentAnnouncements().listen((_) {
          _announced(address);
          unawaited(unfinishedMoves.read(address));
        }),
        host.threadChanges().listen((_) => _threadsChanged(address)),
        host.notices().listen(
          (told) => notices.put(address, told),
          onError: (Object _) => notices.remove(address),
        ),
      ],
    );
    unawaited(unfinishedMoves.put(address, host, environment));
    if (machine == null) {
      _machines.remove(address);
    } else {
      _machines[address] = machine;
    }
  }

  void close(String? address) {
    final host = _hosts.remove(address);
    if (host == null) return;
    notices.remove(address);
    unfinishedMoves.remove(address);
    for (final heard in host.heard) {
      heard.cancel();
    }
    host.backend.close();
  }

  void closeAll() => connected.forEach(close);

  void setProblem(String? address, String? problem) {
    final next = {...problems.value};
    if (problem == null) {
      next.remove(address);
    } else {
      next[address] = problem;
    }
    problems.value = next;
  }
}
