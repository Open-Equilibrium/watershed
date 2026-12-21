import 'dart:async';

import 'package:flutter/widgets.dart';

import '../agent_hosts/agent_hosts.dart';
import '../rust/api/capabilities_area.dart';
import '../rust/api/thread_tools.dart';
import 'sync.dart';

const _stale = Duration(minutes: 10);
const _patience = Duration(seconds: 2);

typedef _Read = ({DateTime at, DateTime? applied, BridgeVersions? versions});

class ServerVersions extends ChangeNotifier {
  ServerVersions(this.sync, {DateTime Function()? clock})
    : _clock = clock ?? DateTime.now {
    sync.addListener(look);
    _lifecycle = AppLifecycleListener(onResume: look);
  }

  final CapabilitiesSync sync;
  final DateTime Function() _clock;
  late final AppLifecycleListener _lifecycle;
  final _reads = <String?, _Read>{};
  final _reading = <String?>{};
  bool _disposed = false;

  AgentHostLinks get _links => sync.hosts.links;

  void look() {
    for (final address in sync.followers) {
      if (!sync.online(address)) {
        if (_reads[address] case final read?) {
          _reads[address] = (
            at: DateTime(0),
            applied: read.applied,
            versions: read.versions,
          );
        }
        continue;
      }
      final read = _reads[address];
      if (read == null ||
          read.applied != sync.appliedOn(address) ||
          _clock().difference(read.at) >= _stale) {
        unawaited(_look(address));
      }
    }
  }

  Future<void> _look(String? address) async {
    if (!_reading.add(address)) return;
    final applied = sync.appliedOn(address);
    BridgeVersions? versions = _reads[address]?.versions;
    try {
      versions = await _links.versions(
        address,
        environment: _links.environmentOf(address),
      );
    } on Object catch (error) {
      debugPrint('Liquid could not read the versions on a host: $error');
    }
    _reading.remove(address);
    if (_disposed) return;
    _reads[address] = (at: _clock(), applied: applied, versions: versions);
    notifyListeners();
    if (applied != sync.appliedOn(address)) look();
  }

  BridgeServerVersion? of(BridgeCapabilityEntry server) {
    final fixed = server.fixedVersion;
    if (fixed == null) return null;
    BridgeServerVersion? newest;
    for (final address in sync.followers) {
      for (final found
          in _reads[address]?.versions?.servers ??
              const <BridgeServerVersion>[]) {
        if (found.server == serverName(server.name) &&
            found.current == fixed &&
            (newest == null ||
                (found.checkedMs ?? 0) > (newest.checkedMs ?? 0))) {
          newest = found;
        }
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

  Iterable<String?> get _online =>
      sync.threadsFirst(sync.followers).where(sync.online);

  Future<List<String>?> fix(String server) async {
    for (final address in _online) {
      try {
        return await _links.fixVersion(
          address,
          server,
          environment: _links.environmentOf(address),
        );
      } on Object {
        return null;
      }
    }
    return null;
  }

  Future<int?> threadsWith(String set) async {
    final counts = await Future.wait([
      for (final address in _online)
        _links
            .setThreads(address, environment: _links.environmentOf(address))
            .timeout(_patience)
            .then<int?>(
              (threads) => threads[set] ?? 0,
              onError: (Object _) => null,
            ),
    ]);
    final known = counts.nonNulls;
    return known.isEmpty ? null : known.reduce((a, b) => a + b);
  }

  @override
  void dispose() {
    _disposed = true;
    _lifecycle.dispose();
    sync.removeListener(look);
    super.dispose();
  }
}
