import 'package:flutter/foundation.dart';

import '../rust/api/host_notices.dart';

class HostNotices {
  final pressures = ValueNotifier<Map<String?, BridgeHostPressure>>(const {});
  final updates = ValueNotifier<Map<String?, List<BridgeProviderUpdate>>>(
    const {},
  );

  void put(String? address, BridgeHostNotices notices) {
    final pressure = notices.pressure;
    if (pressure != null || pressures.value.containsKey(address)) {
      pressures.value = {
        for (final MapEntry(:key, :value) in pressures.value.entries)
          if (key != address) key: value,
        address: ?pressure,
      };
    }
    if (!listEquals(updates.value[address], notices.updates)) {
      updates.value = {...updates.value, address: notices.updates};
    }
  }

  void remove(String? address) {
    if (pressures.value.containsKey(address)) {
      pressures.value = {...pressures.value}..remove(address);
    }
    if (updates.value.containsKey(address)) {
      updates.value = {...updates.value}..remove(address);
    }
  }
}
