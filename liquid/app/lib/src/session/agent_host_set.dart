import 'package:flutter/foundation.dart';

import '../agent_hosts/agent_hosts.dart';
import 'backend.dart';

class AgentHostSet {
  final _hosts = <String?, HostBackend>{};
  final _machines = <String?, String>{};
  final _names = <String?, String>{};

  final problems = ValueNotifier<Map<String?, String>>(const {});

  HostBackend? operator [](String? address) => _hosts[address];

  bool answers(String? address) => _hosts.containsKey(address);

  List<String?> get connected => _hosts.keys.toList();

  List<String?> get addresses =>
      {..._hosts.keys, ...problems.value.keys}.toList();

  String? machineOf(String? address) => _machines[address];

  bool hasName(String? address) => _names.containsKey(address);

  void setName(String? address, String name) => _names[address] = name;

  String nameOf(String? address) =>
      address == null ? thisMacName : _names[address] ?? address;

  Iterable<MapEntry<String?, String>> get names => _names.entries;

  void put(String? address, HostBackend host, String? machine) {
    _hosts.remove(address)?.close();
    _hosts[address] = host;
    if (machine == null) {
      _machines.remove(address);
    } else {
      _machines[address] = machine;
    }
  }

  void close(String? address) => _hosts.remove(address)?.close();

  void closeAll() {
    for (final host in _hosts.values) {
      host.close();
    }
    _hosts.clear();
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
