import 'package:flutter/foundation.dart';

import '../agent_hosts/agent_hosts.dart';

class HostPins() extends ValueNotifier<Set<String?>> {
  this : super(const {});

  AgentHostsController? _hosts;

  bool get kept => _hosts != null;

  Iterable<String?> get savedAddresses => _hosts?.addresses ?? const [];

  void follow(AgentHostsController hosts) {
    void read() {
      if (!setEquals(hosts.value.pinned, value)) value = hosts.value.pinned;
    }

    _hosts = hosts..addListener(read);
    read();
  }

  Future<void> toggle(String? address) =>
      _hosts!.pin(address, pinned: !value.contains(address));

  List<String?> first(Iterable<String?> addresses) =>
      pinnedFirst(addresses, value);
}
