import 'package:flutter/services.dart';

import 'css_value.dart';

const _names = {
  'Arrow Left': 'ArrowLeft',
  'Arrow Right': 'ArrowRight',
  'Arrow Up': 'ArrowUp',
  'Arrow Down': 'ArrowDown',
  'Shift Left': 'Shift',
  'Shift Right': 'Shift',
  'Control Left': 'Control',
  'Control Right': 'Control',
  'Alt Left': 'Alt',
  'Alt Right': 'Alt',
  'Meta Left': 'Meta',
  'Meta Right': 'Meta',
};

const _codes = {
  0x28: 'Enter',
  0x29: 'Escape',
  0x2a: 'Backspace',
  0x2b: 'Tab',
  0x2c: 'Space',
  0x2d: 'Minus',
  0x2e: 'Equal',
  0x2f: 'BracketLeft',
  0x30: 'BracketRight',
  0x31: 'Backslash',
  0x33: 'Semicolon',
  0x34: 'Quote',
  0x35: 'Backquote',
  0x36: 'Comma',
  0x37: 'Period',
  0x38: 'Slash',
  0x39: 'CapsLock',
  0x49: 'Insert',
  0x4a: 'Home',
  0x4b: 'PageUp',
  0x4c: 'Delete',
  0x4d: 'End',
  0x4e: 'PageDown',
  0x4f: 'ArrowRight',
  0x50: 'ArrowLeft',
  0x51: 'ArrowDown',
  0x52: 'ArrowUp',
  0x53: 'NumLock',
  0x54: 'NumpadDivide',
  0x55: 'NumpadMultiply',
  0x56: 'NumpadSubtract',
  0x57: 'NumpadAdd',
  0x58: 'NumpadEnter',
  0x63: 'NumpadDecimal',
  0x64: 'IntlBackslash',
  0xe0: 'ControlLeft',
  0xe1: 'ShiftLeft',
  0xe2: 'AltLeft',
  0xe3: 'MetaLeft',
  0xe4: 'ControlRight',
  0xe5: 'ShiftRight',
  0xe6: 'AltRight',
  0xe7: 'MetaRight',
};

String keyName(KeyEvent event) {
  final key = event.logicalKey;
  if (key == LogicalKeyboardKey.space) return ' ';
  if (key == LogicalKeyboardKey.numpadEnter) return 'Enter';
  final label = key.keyLabel;
  if (label.length != 1) return _names[label] ?? label.replaceAll(' ', '');
  final typed = event.character;
  if (typed != null && typed.isNotEmpty && typed.codeUnitAt(0) >= 32) {
    return typed;
  }
  return HardwareKeyboard.instance.isShiftPressed
      ? label.toUpperCase()
      : label.toLowerCase();
}

String keyCode(KeyEvent event) {
  final usage = event.physicalKey.usbHidUsage;
  if (usage >> 16 != 0x07) return '';
  final key = usage & 0xffff;
  return switch (key) {
    >= 0x04 && <= 0x1d => 'Key${String.fromCharCode(0x41 + key - 0x04)}',
    >= 0x1e && <= 0x26 => 'Digit${key - 0x1d}',
    0x27 => 'Digit0',
    >= 0x3a && <= 0x45 => 'F${key - 0x39}',
    >= 0x59 && <= 0x61 => 'Numpad${key - 0x58}',
    0x62 => 'Numpad0',
    _ => _codes[key] ?? '',
  };
}

Json heldKeys() {
  final keys = HardwareKeyboard.instance;
  return {
    'shiftKey': keys.isShiftPressed,
    'metaKey': keys.isMetaPressed,
    'ctrlKey': keys.isControlPressed,
    'altKey': keys.isAltPressed,
  };
}
