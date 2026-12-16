import 'dart:async';

import 'package:flutter/foundation.dart';

import '../agent_hosts/agent_hosts.dart';
import '../rust/api/events.dart';
import 'backend.dart';

class AgentHostSet {
  AgentHostSet(this._announced);

  final void Function() _announced;
  final _hosts = <String?, HostBackend>{};
  final _announcements = <String?, StreamSubscription<BridgeEvent>>{};
  final _machines = <String?, String>{};
  final _names = <String?, String>{};
  final _environments = <String?, String>{};
  final _learning = <String?, Future<void>>{};

  final problems = ValueNotifier<Map<String?, String>>(const {});

  HostBackend? operator [](String? address) => _hosts[address];

  bool answers(String? address) => _hosts.containsKey(address);

  List<String?> get connected => _hosts.keys.toList();

  List<String?> get addresses =>
      {..._hosts.keys, ...problems.value.keys}.toList();

  String? environmentOf(String? address) => _environments[address];

  Future<void> learnEnvironment(String? address, HostBackend host) {
    final learned = host.environmentId().then((environment) {
      if (identical(_hosts[address], host)) {
        _environments[address] = environment;
      }
    });
    _learning[address] = learned;
    return learned;
  }

  Future<void> environmentLearning(String? address) =>
      _learning[address]?.catchError((Object _) {}) ?? Future.value();

  String? machineOf(String? address) => _machines[address];

  bool hasName(String? address) => _names.containsKey(address);

  void setName(String? address, String name) => _names[address] = name;

  String nameOf(String? address) =>
      address == null ? thisMacName : _names[address] ?? address;

  Iterable<MapEntry<String?, String>> get names => _names.entries;

  void put(String? address, HostBackend host, String? machine) {
    _drop(address);
    _hosts[address] = host;
    _announcements[address] = host.agentAnnouncements().listen(
      (_) => _announced(),
    );
    if (machine == null) {
      _machines.remove(address);
    } else {
      _machines[address] = machine;
    }
  }

  void close(String? address) => _drop(address);

  void closeAll() {
    for (final address in _hosts.keys.toList()) {
      _drop(address);
    }
  }

  void _drop(String? address) {
    _announcements.remove(address)?.cancel();
    _environments.remove(address);
    _hosts.remove(address)?.close();
  }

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
