import 'package:flutter/gestures.dart';
import 'package:flutter/services.dart';

int pressedModifiers() {
  final keys = HardwareKeyboard.instance;
  return (keys.isAltPressed ? 1 : 0) |
      (keys.isControlPressed ? 2 : 0) |
      (keys.isMetaPressed ? 4 : 0) |
      (keys.isShiftPressed ? 8 : 0);
}

const _named = <int, (String, int)>{
  0x28: ('Enter', 13),
  0x29: ('Escape', 27),
  0x2a: ('Backspace', 8),
  0x2b: ('Tab', 9),
  0x2c: ('Space', 32),
  0x2d: ('Minus', 189),
  0x2e: ('Equal', 187),
  0x2f: ('BracketLeft', 219),
  0x30: ('BracketRight', 221),
  0x31: ('Backslash', 220),
  0x33: ('Semicolon', 186),
  0x34: ('Quote', 222),
  0x35: ('Backquote', 192),
  0x36: ('Comma', 188),
  0x37: ('Period', 190),
  0x38: ('Slash', 191),
  0x39: ('CapsLock', 20),
  0x49: ('Insert', 45),
  0x4a: ('Home', 36),
  0x4b: ('PageUp', 33),
  0x4c: ('Delete', 46),
  0x4d: ('End', 35),
  0x4e: ('PageDown', 34),
  0x4f: ('ArrowRight', 39),
  0x50: ('ArrowLeft', 37),
  0x51: ('ArrowDown', 40),
  0x52: ('ArrowUp', 38),
  0xe0: ('ControlLeft', 17),
  0xe1: ('ShiftLeft', 16),
  0xe2: ('AltLeft', 18),
  0xe3: ('MetaLeft', 91),
  0xe4: ('ControlRight', 17),
  0xe5: ('ShiftRight', 16),
  0xe6: ('AltRight', 18),
  0xe7: ('MetaRight', 93),
};

const _pad = {
  0x54: ('NumpadDivide', '/', 111),
  0x55: ('NumpadMultiply', '*', 106),
  0x56: ('NumpadSubtract', '-', 109),
  0x57: ('NumpadAdd', '+', 107),
  0x58: ('NumpadEnter', 'Enter', 13),
  0x63: ('NumpadDecimal', '.', 110),
  0x67: ('NumpadEqual', '=', 187),
  0x85: ('NumpadComma', ',', 108),
};

const _navigation = <(LogicalKeyboardKey, int)>[
  (.end, 0x4d),
  (.arrowDown, 0x51),
  (.pageDown, 0x4e),
  (.arrowLeft, 0x50),
  (.clear, 0),
  (.arrowRight, 0x4f),
  (.home, 0x4a),
  (.arrowUp, 0x52),
  (.pageUp, 0x4b),
  (.insert, 0x49),
  (.delete, 0x4c),
];

const _keys = <String, String>{
  'ControlLeft': 'Control',
  'ControlRight': 'Control',
  'ShiftLeft': 'Shift',
  'ShiftRight': 'Shift',
  'AltLeft': 'Alt',
  'AltRight': 'Alt',
  'MetaLeft': 'Meta',
  'MetaRight': 'Meta',
  'Space': ' ',
};

(String, int)? _code(int usage) {
  if (usage >= 0x04 && usage <= 0x1d) {
    final letter = String.fromCharCode(0x41 + usage - 0x04);
    return ('Key$letter', letter.codeUnitAt(0));
  }
  if (usage >= 0x1e && usage <= 0x27) {
    final digit = (usage - 0x1d) % 10;
    return ('Digit$digit', 0x30 + digit);
  }
  if (usage >= 0x3a && usage <= 0x45) {
    final number = usage - 0x39;
    return ('F$number', 111 + number);
  }
  return _named[usage];
}

(String, String, int) _key(KeyEvent event, int modifiers, bool linux) {
  final usage = event.physicalKey.usbHidUsage & 0xffff;
  final logical = event.logicalKey;
  final character = printableCharacter(event.character)
      ? event.character
      : null;
  if (usage >= 0x59 && usage <= 0x63) {
    final digit = (usage - 0x58) % 10;
    final code = usage == 0x63 ? 'NumpadDecimal' : 'Numpad$digit';
    final (navKey, navUsage) = _navigation[usage - 0x59];
    if (logical == navKey || linux && character == null) {
      final (key, number) = _named[navUsage] ?? ('Clear', 12);
      return (code, key, number);
    }
    if (usage != 0x63) return (code, character ?? '$digit', 96 + digit);
  }
  if (_pad[usage] case final pad?) return (pad.$1, character ?? pad.$2, pad.$3);
  final (code, fallback) = _code(usage) ?? ('', 0);
  final id = logical.keyId;
  final letter = id >= 97 && id <= 122;
  final keyCode = letter
      ? id - 32
      : id >= 48 && id <= 57
      ? id
      : fallback;
  final key =
      _keys[code] ??
      character ??
      switch (usage) {
        _ when letter && modifiers & 8 == 0 => String.fromCharCode(id),
        >= 0x2d && <= 0x38 => logical.keyLabel,
        _ when _named.containsKey(usage) => code,
        _ => logical.keyLabel,
      };
  return (code, key, keyCode);
}

bool printableCharacter(String? character) =>
    character != null &&
    character.runes.length == 1 &&
    character.codeUnitAt(0) >= 0x20 &&
    character.codeUnitAt(0) != 0x7f;

Map<String, Object?>? keyMessage(
  KeyEvent event, {
  required int modifiers,
  bool linux = false,
}) {
  final action = event is KeyUpEvent ? 'up' : 'down';
  final (code, key, keyCode) = _key(event, modifiers, linux);
  if (key.isEmpty) return null;
  final command = modifiers & 6 != 0;
  final text = command || action == 'up'
      ? null
      : key == 'Enter'
      ? '\r'
      : printableCharacter(event.character)
      ? event.character
      : null;
  return {
    'type': 'key',
    'action': action,
    'key': key,
    'code': code,
    'keyCode': keyCode,
    'text': ?text,
    'modifiers': modifiers,
  };
}

const _clickTime = Duration(milliseconds: 500);
const _clickSlop = 4.0;

class ClickCounter() {
  String? _button;
  Offset _at = .zero;
  Duration _time = .zero;
  var _count = 0;

  int press(String button, Offset at, Duration time) {
    final again =
        button == _button &&
        time - _time <= _clickTime &&
        (at - _at).distance <= _clickSlop;
    _count = again ? _count + 1 : 1;
    _button = button;
    _at = at;
    _time = time;
    return _count;
  }
}

String _button(int bits) => bits & kPrimaryButton != 0
    ? 'left'
    : bits & kSecondaryButton != 0
    ? 'right'
    : bits & kMiddleMouseButton != 0
    ? 'middle'
    : 'none';

class MouseState() {
  final _clicks = ClickCounter();
  var _buttons = 0;
  var _count = 0;

  Map<String, Object?> event(
    PointerEvent event,
    Offset at, {
    required int modifiers,
  }) {
    final buttons = event.buttons & 7;
    final (action, button) = switch (event) {
      PointerDownEvent() => ('down', _button(buttons & ~_buttons)),
      PointerUpEvent() ||
      PointerCancelEvent() => ('up', _button(_buttons & ~buttons)),
      _ => ('move', _button(buttons)),
    };
    if (action == 'down') {
      _count = _clicks.press(button, at, event.timeStamp);
    }
    _buttons = buttons;
    return {
      'type': 'mouse',
      'action': action,
      'x': at.dx,
      'y': at.dy,
      'modifiers': modifiers,
      'button': button,
      'buttons': buttons,
      'clickCount': action == 'move' ? 0 : _count,
    };
  }
}

Map<String, Object?> wheelMessage(
  Offset at,
  Offset delta, {
  required int modifiers,
}) => {
  'type': 'wheel',
  'x': at.dx,
  'y': at.dy,
  'deltaX': delta.dx,
  'deltaY': delta.dy,
  'modifiers': modifiers,
};
