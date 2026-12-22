import 'dart:async';

import '../agent_hosts/agent_hosts.dart' show messageOf;
import '../rust/api/thread_tools.dart';
import 'host_readings.dart';
import 'sync.dart';

class ServerToolLists extends HostReadings<List<BridgeServerTools>> {
  ServerToolLists(CapabilitiesSync sync, {super.clock})
    : super(sync, 'tools of the MCP servers', const Duration(seconds: 30));

  final _looking = <String>{};
  final _problems = <String, String>{};

  @override
  Future<List<BridgeServerTools>> read(String? address, String? environment) =>
      links.serverTools(address, environment: environment);

  BridgeServerTools? of(String server) {
    BridgeServerTools? newest;
    for (final found in held.expand((servers) => servers)) {
      if (found.server == server &&
          (newest == null || found.seenMs > newest.seenMs)) {
        newest = found;
      }
    }
    return newest;
  }

  String? get host => switch (online.toList()) {
    [final first, ...] => sync.nameOf(first),
    _ => null,
  };

  bool looksUp(String server) => _looking.contains(server);

  String? problemOf(String server) => _problems[server];

  Future<void> lookUp(String server) async {
    final hosts = online.toList();
    if (hosts.isEmpty || !_looking.add(server)) return;
    _problems.remove(server);
    changed();
    final address = hosts.first;
    try {
      final found = await links.lookUpTools(
        address,
        server,
        environment: links.environmentOf(address),
      );
      replace(
        address,
        (held) => [
          for (final known in held ?? const <BridgeServerTools>[])
            if (known.server != server) known,
          found,
        ],
      );
    } on Object catch (error) {
      _problems[server] = messageOf(error);
    }
    _looking.remove(server);
    changed();
  }
}
