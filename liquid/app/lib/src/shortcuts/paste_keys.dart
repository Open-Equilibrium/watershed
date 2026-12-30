import 'package:flutter/services.dart';

import 'keymap.dart';

bool isPaste(KeyEvent event) => _pastes(event, shift: false);

bool isPlainPaste(KeyEvent event) => _pastes(event, shift: true);

bool _pastes(KeyEvent event, {required bool shift}) {
  final keys = HardwareKeyboard.instance;
  return event.logicalKey == .keyV &&
      keys.isLeadPressed &&
      keys.isShiftPressed == shift &&
      !keys.isOtherLeadPressed &&
      !keys.isAltPressed;
}
