import 'dart:async';

import 'package:flutter/foundation.dart';

import '../rust/api/host_notices.dart';
import '../text.dart';
import 'backend.dart';
import 'update_rows.dart';

typedef AskedUpdate = ({String? address, String instance});

class HostNotices() {
  final pressures = ValueNotifier<Map<String?, BridgeHostPressure>>(const {});
  final updates = ValueNotifier<HostUpdates>(const {});
  final providers = ValueNotifier<Map<String?, List<BridgeProviderLabel>>>(
    const {},
  );
  final dismissed = ValueNotifier<Set<UpdateKey>>(const {});
  final asked = ValueNotifier<Map<AskedUpdate, String?>>(const {});
  final _met = <String?>{};

  late final Listenable updateNews = .merge([updates, asked]);

  HostUpdates get shownUpdates => {
    for (final address in updates.value.keys) address: updatesAt(address),
  };

  List<BridgeProviderUpdate> updatesAt(String? address) => [
    for (final update
        in updates.value[address] ?? const <BridgeProviderUpdate>[])
      _withAsked((address: address, instance: update.instance), update),
  ];

  BridgeProviderUpdate _withAsked(
    AskedUpdate key,
    BridgeProviderUpdate update,
  ) {
    if (updateActive(update) || !asked.value.containsKey(key)) return update;
    final refusal = asked.value[key];
    return BridgeProviderUpdate(
      instance: update.instance,
      driver: update.driver,
      name: update.name,
      version: update.version,
      latest: update.latest,
      canUpdate: update.canUpdate,
      state: refusal == null ? .queued : .failed,
      message: refusal,
    );
  }

  void start(UpdateRow row, HostBackend? host) {
    final address = row.address;
    final now = updatesAt(address);
    final instance = instanceToAsk(row, now);
    final instances = {for (final shown in row.shown) shown.instance};
    dismiss([
      for (final update in now)
        if (instances.contains(update.instance) && updateEnded(update))
          updateKey(address, update),
    ]);
    if (host != null && instance != null) {
      unawaited(update(address, host, instance));
    }
  }

  Future<void> update(
    String? address,
    HostBackend host,
    String instance,
  ) async {
    final key = (address: address, instance: instance);
    if (_waits(key)) return;
    asked.value = {...asked.value, key: null};
    String? refusal;
    try {
      await host.updateProvider(instance);
    } on Object catch (error) {
      refusal = messageOf(error);
    }
    if (!_waits(key)) return;
    asked.value = {
      for (final MapEntry(key: other, :value) in asked.value.entries)
        if (other != key) other: value,
      key: ?refusal,
    };
  }

  bool _waits(AskedUpdate key) =>
      asked.value.containsKey(key) && asked.value[key] == null;

  void _forgetAsked(bool Function(AskedUpdate key, String? refusal) gone) {
    if (!asked.value.entries.any((entry) => gone(entry.key, entry.value))) {
      return;
    }
    asked.value = {
      for (final MapEntry(:key, :value) in asked.value.entries)
        if (!gone(key, value)) key: value,
    };
  }

  void dismiss(Iterable<UpdateKey> ended) {
    final gone = {
      for (final (:address, :instance, state: _, at: _) in ended)
        (address: address, instance: instance),
    };
    final refused = {
      for (final MapEntry(:key, :value) in asked.value.entries)
        if (value != null && gone.contains(key)) key,
    };
    _forgetAsked((key, _) => refused.contains(key));
    dismissed.value = {
      ...dismissed.value,
      for (final key in ended)
        if (!refused.contains((address: key.address, instance: key.instance)))
          key,
      for (final (:address, :instance) in refused)
        for (final update
            in updates.value[address] ?? const <BridgeProviderUpdate>[])
          if (update.instance == instance && updateEnded(update))
            updateKey(address, update),
    };
  }

  void _hostAnswered(String? address, List<BridgeProviderUpdate> next) {
    BridgeProviderUpdate? of(List<BridgeProviderUpdate>? all, String instance) {
      return all?.where((update) => update.instance == instance).firstOrNull;
    }

    _forgetAsked((key, refusal) {
      if (key.address != address) return false;
      final now = of(next, key.instance);
      return now == null ||
          refusal != null && now != of(updates.value[address], key.instance);
    });
  }

  void put(String? address, BridgeHostNotices notices) {
    if (notices.providers.isNotEmpty &&
        !listEquals(providers.value[address], notices.providers)) {
      providers.value = {...providers.value, address: notices.providers};
    }
    final pressure = notices.pressure;
    if (pressure != null || pressures.value.containsKey(address)) {
      pressures.value = {
        for (final MapEntry(:key, :value) in pressures.value.entries)
          if (key != address) key: value,
        address: ?pressure,
      };
    }
    if (_met.add(address)) {
      dismiss([
        for (final update in notices.updates)
          if (updateEnded(update)) updateKey(address, update),
      ]);
    }
    if (!listEquals(updates.value[address], notices.updates)) {
      _hostAnswered(address, notices.updates);
      updates.value = {...updates.value, address: notices.updates};
    }
  }

  void remove(String? address) {
    _forgetAsked((key, _) => key.address == address);
    if (providers.value.containsKey(address)) {
      providers.value = {...providers.value}..remove(address);
    }
    if (pressures.value.containsKey(address)) {
      pressures.value = {...pressures.value}..remove(address);
    }
    if (updates.value.containsKey(address)) {
      updates.value = {...updates.value}..remove(address);
    }
  }
}
