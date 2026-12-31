import 'package:flutter/services.dart';

final _names = <LogicalKeyboardKey, (int, int)>{
  .tab: (0xff09, 9),
  .enter: (0xff0d, 13),
  .numpadEnter: (0xff0d, 13),
  .escape: (0xff1b, 27),
  .backspace: (0xff08, 8),
  .delete: (0xffff, 46),
  .home: (0xff50, 36),
  .end: (0xff57, 35),
  .pageUp: (0xff55, 33),
  .pageDown: (0xff56, 34),
  .arrowLeft: (0xff51, 37),
  .arrowUp: (0xff52, 38),
  .arrowRight: (0xff53, 39),
  .arrowDown: (0xff54, 40),
};

final _places = <PhysicalKeyboardKey, int>{
  .tab: 23, .enter: 36, .escape: 9, .backspace: 22, .delete: 119, .home: 110, .end: 115, .pageUp: 112, .pageDown: 117,
  .arrowLeft: 113, .arrowUp: 111, .arrowRight: 114, .arrowDown: 116, .space: 65,
  .digit1: 10, .digit2: 11, .digit3: 12, .digit4: 13, .digit5: 14, .digit6: 15, .digit7: 16, .digit8: 17, .digit9: 18, .digit0: 19,
  .keyQ: 24, .keyW: 25, .keyE: 26, .keyR: 27, .keyT: 28, .keyY: 29, .keyU: 30, .keyI: 31, .keyO: 32, .keyP: 33,
  .keyA: 38, .keyS: 39, .keyD: 40, .keyF: 41, .keyG: 42, .keyH: 43, .keyJ: 44, .keyK: 45, .keyL: 46,
  .keyZ: 52, .keyX: 53, .keyC: 54, .keyV: 55, .keyB: 56, .keyN: 57, .keyM: 58,
};

int held() {
  final keys = HardwareKeyboard.instance;
  return (keys.isShiftPressed ? 1 : 0) | (keys.isControlPressed ? 2 : 0) | (keys.isAltPressed ? 4 : 0) | (keys.isMetaPressed ? 8 : 0);
}

Map<String, Object?>? keyed(KeyEvent event) {
  final text = event.character ?? (event.logicalKey.keyLabel.length == 1 ? event.logicalKey.keyLabel.toLowerCase() : '');
  final named = _names[event.logicalKey];
  if (named == null && text.isEmpty) return null;
  return {
    'op': 'key',
    'down': event is! KeyUpEvent,
    'repeat': event is KeyRepeatEvent,
    'code': _places[event.physicalKey] ?? 0,
    ...lettered(text, named),
    'name': named == null ? text : event.logicalKey.keyLabel.replaceAll(' ', ''),
    'mods': held(),
  };
}

Map<String, Object?> lettered(String text, [(int, int)? named]) {
  final rune = text.isEmpty ? 0 : text.runes.first;
  final plain = RegExp(r'^[a-zA-Z0-9 ]$').hasMatch(text) ? text.toUpperCase().codeUnitAt(0) : 0;
  return {
    'sym': named?.$1 ?? (rune < 0x100 ? rune : 0x01000000 | rune),
    'vk': named?.$2 ?? plain,
    'text': named == null ? text : '',
  };
}
