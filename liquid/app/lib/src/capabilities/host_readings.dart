import 'dart:async';

import 'package:flutter/widgets.dart';

import '../agent_hosts/agent_hosts.dart';
import 'sync.dart';

typedef _Read<T> = ({DateTime at, DateTime? applied, T? value});

abstract class HostReadings<T extends Object> extends ChangeNotifier {
  HostReadings(this.sync, this._what, this._stale, {DateTime Function()? clock})
    : _clock = clock ?? DateTime.now {
    sync.addListener(look);
    _lifecycle = AppLifecycleListener(onResume: look);
  }

  final CapabilitiesSync sync;
  final String _what;
  final Duration _stale;
  final DateTime Function() _clock;
  late final AppLifecycleListener _lifecycle;
  final _reads = <String?, _Read<T>>{};
  final _reading = <String?>{};
  final _outdated = <String?>{};
  bool _disposed = false;

  @protected
  AgentHostLinks get links => sync.hosts.links;

  @protected
  Future<T> read(String? address, String? environment);

  Iterable<T> get held =>
      sync.followers.map((address) => _reads[address]?.value).nonNulls;

  @protected
  Iterable<String?> get online =>
      sync.threadsFirst(sync.followers).where(sync.online);

  void look() {
    for (final address in sync.followers) {
      if (!sync.online(address)) {
        _age(address);
        continue;
      }
      final read = _reads[address];
      if (read == null ||
          read.applied != sync.appliedOn(address) ||
          _clock().difference(read.at) >= _stale) {
        unawaited(refresh(address));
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

  @protected
  Future<void> refresh(String? address) async {
    if (!_reading.add(address)) return;
    final applied = sync.appliedOn(address);
    T? value = _reads[address]?.value;
    try {
      value = await read(address, links.environmentOf(address));
    } on Object catch (error) {
      debugPrint('Liquid could not read the $_what on a host: $error');
    }
    _reading.remove(address);
    if (_disposed) return;
    if (_outdated.remove(address)) return refresh(address);
    _reads[address] = (at: _clock(), applied: applied, value: value);
    notifyListeners();
    if (applied != sync.appliedOn(address)) look();
  }

  @protected
  void replace(String? address, T Function(T? held) next) {
    final read = _reads[address];
    _reads[address] = (
      at: read?.at ?? DateTime(0),
      applied: read?.applied,
      value: next(read?.value),
    );
    if (_reading.contains(address)) _outdated.add(address);
    changed();
  }

  @protected
  void changed() {
    if (!_disposed) notifyListeners();
  }

  @override
  void dispose() {
    _disposed = true;
    _lifecycle.dispose();
    sync.removeListener(look);
    super.dispose();
  }
}
