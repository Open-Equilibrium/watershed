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

const _typed = {
  'Space',
  'Minus',
  'Equal',
  'BracketLeft',
  'BracketRight',
  'Backslash',
  'Semicolon',
  'Quote',
  'Backquote',
  'Comma',
  'Period',
  'Slash',
};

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

(String, int)? _code(PhysicalKeyboardKey key) {
  final usage = key.usbHidUsage & 0xffff;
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

bool printableCharacter(String? character) =>
    character != null &&
    character.runes.length == 1 &&
    character.codeUnitAt(0) >= 0x20 &&
    character.codeUnitAt(0) != 0x7f;

Map<String, Object?>? keyMessage(KeyEvent event, {required int modifiers}) {
  final action = event is KeyUpEvent ? 'up' : 'down';
  final (code, keyCode) = _code(event.physicalKey) ?? ('', 0);
  final character = event.character;
  final printable = printableCharacter(character);
  final key = switch (_keys[code]) {
    final String named => named,
    _ when printable => character!,
    _ when _named.containsValue((code, keyCode)) && !_typed.contains(code) =>
      code,
    _ => event.logicalKey.keyLabel,
  };
  if (key.isEmpty) return null;
  final command = modifiers & 6 != 0;
  final text = command || action == 'up'
      ? null
      : key == 'Enter'
      ? '\r'
      : printable
      ? character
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
