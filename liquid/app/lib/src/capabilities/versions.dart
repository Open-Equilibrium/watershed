import 'dart:async';

import 'package:flutter/widgets.dart';

import '../agent_hosts/host_capabilities.dart';
import '../rust/api/capabilities_area.dart';
import '../rust/api/thread_tools.dart';
import 'sync.dart';

const _patience = Duration(seconds: 2);

typedef _Read = ({DateTime at, DateTime? applied, BridgeVersions? value});

class ServerVersions(final CapabilitiesSync sync) extends ChangeNotifier {
  this {
    sync.addListener(look);
    _lifecycle = AppLifecycleListener(onResume: look);
  }

  late final AppLifecycleListener _lifecycle;
  final _reads = <String?, _Read>{};
  final _reading = <String?>{};
  bool _disposed = false;

  Iterable<BridgeVersions> get _held =>
      sync.followers.map((address) => _reads[address]?.value).nonNulls;

  Iterable<String?> get _online =>
      sync.threadsFirst(sync.followers).where(sync.online);

  HostCapabilities _host(String? address) {
    final links = sync.hosts.links;
    return links.host(address, links.environmentOf(address));
  }

  void look() {
    for (final address in sync.followers) {
      if (!sync.online(address)) {
        _age(address);
        continue;
      }
      final read = _reads[address];
      if (read == null ||
          read.applied != sync.appliedOn(address) ||
          DateTime.now().difference(read.at) >= const Duration(minutes: 10)) {
        unawaited(_refresh(address));
      }
    }
  }

  void _age(String? address) {
    if (_reads[address] case final read?) {
      _reads[address] = (
        at: DateTime(0),
        applied: read.applied,
        value: read.value,
      );
    }
  }

  Future<void> _refresh(String? address) async {
    if (!_reading.add(address)) return;
    final applied = sync.appliedOn(address);
    BridgeVersions? value = _reads[address]?.value;
    try {
      value = await _host(address).capabilitiesVersions();
    } on Object catch (error) {
      debugPrint('Liquid could not read the versions on a host: $error');
    }
    _reading.remove(address);
    if (_disposed) return;
    _reads[address] = (at: DateTime.now(), applied: applied, value: value);
    notifyListeners();
    if (applied != sync.appliedOn(address)) look();
  }

  @override
  void dispose() {
    _disposed = true;
    _lifecycle.dispose();
    sync.removeListener(look);
    super.dispose();
  }

  BridgeServerVersion? of(BridgeCapabilityEntry server) {
    final fixed = server.fixedVersion;
    if (fixed == null) return null;
    BridgeServerVersion? newest;
    for (final found in _held.expand((versions) => versions.servers)) {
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
    for (final address in _online) {
      try {
        return await _host(address).capabilitiesFixVersion(server);
      } on Object {
        return null;
      }
    }
    return null;
  }

  Future<int?> threadsWith(String set) async {
    final counts = await Future.wait([
      for (final address in _online)
        Future.sync(() => _host(address).capabilitiesSetThreads())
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
