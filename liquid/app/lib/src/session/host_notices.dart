import 'package:flutter/foundation.dart';

import '../rust/api/host_notices.dart';

typedef HostUpdates = Map<String?, List<BridgeProviderUpdate>>;

typedef UpdateKey = ({
  String? address,
  String instance,
  BridgeUpdateState state,
  int? at,
});

UpdateKey updateKey(String? address, BridgeProviderUpdate update) => (
  address: address,
  instance: update.instance,
  state: update.state,
  at: update.finishedMs,
);

bool updateEnded(BridgeProviderUpdate update) => switch (update.state) {
  BridgeUpdateState.succeeded ||
  BridgeUpdateState.failed ||
  BridgeUpdateState.unchanged => true,
  _ => false,
};

class HostNotices {
  final pressures = ValueNotifier<Map<String?, BridgeHostPressure>>(const {});
  final updates = ValueNotifier<HostUpdates>(const {});
  final providers = ValueNotifier<Map<String?, List<BridgeProviderLabel>>>(
    const {},
  );
  final dismissed = ValueNotifier<Set<UpdateKey>>(const {});

  void dismiss(Iterable<UpdateKey> ended) =>
      dismissed.value = {...dismissed.value, ...ended};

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
    if (!updates.value.containsKey(address)) {
      dismiss([
        for (final update in notices.updates)
          if (updateEnded(update)) updateKey(address, update),
      ]);
    }
    if (!listEquals(updates.value[address], notices.updates)) {
      updates.value = {...updates.value, address: notices.updates};
    }
  }

  void remove(String? address) {
    if (providers.value.containsKey(address)) {
      providers.value = {...providers.value}..remove(address);
    }
    if (pressures.value.containsKey(address)) {
      pressures.value = {...pressures.value}..remove(address);
    }
    if (updates.value.containsKey(address)) {
      updates.value = {...updates.value}..remove(address);
      dismissed.value = {
        for (final key in dismissed.value)
          if (key.address != address) key,
      };
    }
  }
}
