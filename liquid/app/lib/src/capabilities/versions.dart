import 'dart:async';

import '../rust/api/capabilities_area.dart';
import '../rust/api/thread_tools.dart';
import 'host_readings.dart';
import 'sync.dart';

const _patience = Duration(seconds: 2);

class ServerVersions(CapabilitiesSync sync, {super.clock})
    extends HostReadings<BridgeVersions> {
  this : super(sync, 'versions', const Duration(minutes: 10));

  @override
  Future<BridgeVersions> read(String? address, String? environment) =>
      links.host(address, environment).capabilitiesVersions();

  BridgeServerVersion? of(BridgeCapabilityEntry server) {
    final fixed = server.fixedVersion;
    if (fixed == null) return null;
    BridgeServerVersion? newest;
    for (final found in held.expand((versions) => versions.servers)) {
      if (found.server == serverName(server.name) &&
          found.current == fixed &&
          (newest == null ||
              (found.checkedMs ?? 0) > (newest.checkedMs ?? 0))) {
        newest = found;
      }
    }
    return newest;
  }

  String? updateOf(BridgeCapabilityEntry server) => switch (of(server)) {
    BridgeServerVersion(newer: true, :final latest?)
        when latest != server.skippedVersion =>
      latest,
    _ => null,
  };

  Future<List<String>?> fix(String server) async {
    for (final address in online) {
      try {
        return await links
            .host(address, links.environmentOf(address))
            .capabilitiesFixVersion(server);
      } on Object {
        return null;
      }
    }
    return null;
  }

  Future<int?> threadsWith(String set) async {
    final counts = await Future.wait([
      for (final address in online)
        Future.sync(
              () => links
                  .host(address, links.environmentOf(address))
                  .capabilitiesSetThreads(),
            )
            .timeout(_patience)
            .then<int?>(
              (threads) => threads[set] ?? 0,
              onError: (Object _) => null,
            ),
    ]);
    final known = counts.nonNulls;
    return known.isEmpty ? null : known.reduce((a, b) => a + b);
  }
}
