import 'dart:async';

import '../menu.dart';
import '../session/session_state.dart';

class HostOrder() {
  List<String?>? _held;

  void hold(SessionState state) => _held = state.hostAddresses;

  void release() => _held = null;

  List<String?> of(SessionState state) {
    final now = state.hostAddresses;
    final held = _held;
    if (held == null) return now;
    return [
      for (final address in held)
        if (now.contains(address)) address,
      for (final address in now)
        if (!held.contains(address)) address,
    ];
  }
}

List<MenuEntry> hostRows(
  SessionState state,
  HostOrder order,
  MenuRow Function(String? address, MenuPin? pin) row,
) {
  final pins = state.hostPins;
  final addresses = order.of(state);
  final firstOther = addresses.indexWhere(
    (address) => !pins.value.contains(address),
  );
  final sectioned =
      firstOther > 0 &&
      addresses.skip(firstOther).every((it) => !pins.value.contains(it));
  return [
    for (final (index, address) in addresses.indexed) ...[
      if (sectioned && index == firstOther) const MenuDivider(),
      row(
        address,
        pins.kept && addresses.length > 1
            ? (
                name: state.hostNameOf(address),
                on: pins.value.contains(address),
                toggle: () => unawaited(state.toggleHostPin(address)),
              )
            : null,
      ),
    ],
  ];
}
