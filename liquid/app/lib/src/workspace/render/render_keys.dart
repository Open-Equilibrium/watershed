import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

const _named = {
  'Space': (PhysicalKeyboardKey.space, LogicalKeyboardKey.space),
  'Enter': (PhysicalKeyboardKey.enter, LogicalKeyboardKey.enter),
  'Escape': (PhysicalKeyboardKey.escape, LogicalKeyboardKey.escape),
  'Tab': (PhysicalKeyboardKey.tab, LogicalKeyboardKey.tab),
  'Backspace': (PhysicalKeyboardKey.backspace, LogicalKeyboardKey.backspace),
  'Delete': (PhysicalKeyboardKey.delete, LogicalKeyboardKey.delete),
  'Home': (PhysicalKeyboardKey.home, LogicalKeyboardKey.home),
  'End': (PhysicalKeyboardKey.end, LogicalKeyboardKey.end),
  'PageUp': (PhysicalKeyboardKey.pageUp, LogicalKeyboardKey.pageUp),
  'PageDown': (PhysicalKeyboardKey.pageDown, LogicalKeyboardKey.pageDown),
  'ArrowLeft': (PhysicalKeyboardKey.arrowLeft, LogicalKeyboardKey.arrowLeft),
  'ArrowRight': (PhysicalKeyboardKey.arrowRight, LogicalKeyboardKey.arrowRight),
  'ArrowUp': (PhysicalKeyboardKey.arrowUp, LogicalKeyboardKey.arrowUp),
  'ArrowDown': (PhysicalKeyboardKey.arrowDown, LogicalKeyboardKey.arrowDown),
};

const _together = {
  'Shift': (PhysicalKeyboardKey.shiftLeft, LogicalKeyboardKey.shiftLeft),
  'Alt': (PhysicalKeyboardKey.altLeft, LogicalKeyboardKey.altLeft),
  'Control': (PhysicalKeyboardKey.controlLeft, LogicalKeyboardKey.controlLeft),
  'Meta': (PhysicalKeyboardKey.metaLeft, LogicalKeyboardKey.metaLeft),
};

final _combined = RegExp('^((?:(?:${_together.keys.join('|')})\\+)*)(.+)\$');

final class HeldKey(String wanted) {
  this {
    final parts = _combined.firstMatch(wanted);
    name = parts?[2] ?? '';
    modifiers = [...?parts?[1]?.split('+').where((key) => key.isNotEmpty)];
    if (name.length != 1 && !_named.containsKey(name)) {
      throw 'Unknown key: $wanted. Use one letter or ${_named.keys.join(', ')}, '
          'after ${_together.keys.map((key) => '$key+').join(', ')} if held with it.';
    }
  }

  late final String name;
  late final List<String> modifiers;

  late final int _letter = name.toLowerCase().codeUnitAt(0);
  late final LogicalKeyboardKey _key =
      _named[name]?.$2 ?? LogicalKeyboardKey(_letter);
  late final PhysicalKeyboardKey _place =
      _named[name]?.$1 ??
      (_letter >= 0x61 && _letter <= 0x7a
          ? PhysicalKeyboardKey(0x70004 + _letter - 0x61)
          : const PhysicalKeyboardKey(0));

  String? get _written => name == 'Space'
      ? ' '
      : name.length != 1 ||
            modifiers.any((key) => key == 'Control' || key == 'Meta')
      ? null
      : modifiers.contains('Shift')
      ? name.toUpperCase()
      : name;

  FocusNode? get _focused => FocusManager.instance.primaryFocus;

  void down() {
    final focused = _focused;
    if (name != 'Tab' && (focused == null || focused is FocusScopeNode)) {
      throw 'Nothing has the focus for the key $name. Click an element first, or press Tab.';
    }
    for (final key in modifiers) {
      final (place, held) = _together[key]!;
      _tell(
        KeyDownEvent(physicalKey: place, logicalKey: held, timeStamp: _now),
      );
    }
    _pressed(
      KeyDownEvent(
        physicalKey: _place,
        logicalKey: _key,
        character: _written,
        timeStamp: _now,
      ),
    );
  }

  void again() => _pressed(
    KeyRepeatEvent(
      physicalKey: _place,
      logicalKey: _key,
      character: _written,
      timeStamp: _now,
    ),
  );

  void up() {
    _heard(
      _focused,
      KeyUpEvent(physicalKey: _place, logicalKey: _key, timeStamp: _now),
    );
    for (final key in modifiers.reversed) {
      final (place, held) = _together[key]!;
      _tell(KeyUpEvent(physicalKey: place, logicalKey: held, timeStamp: _now));
    }
  }

  void _pressed(KeyEvent event) {
    final focused = _focused;
    if (_heard(focused, event)) return;
    if (name != 'Tab') return _edit(_fieldOf(focused), name, _written);
    modifiers.contains('Shift')
        ? focused?.previousFocus()
        : focused?.nextFocus();
  }

  void _tell(KeyEvent event) {
    HardwareKeyboard.instance.handleKeyEvent(event);
    _heard(_focused, event);
  }
}

Duration get _now =>
    Duration(milliseconds: DateTime.now().millisecondsSinceEpoch);

EditableTextState? _fieldOf(FocusNode? focused) =>
    focused?.context?.findAncestorStateOfType<EditableTextState>();

void _edit(EditableTextState? field, String key, String? character) {
  if (field == null) return;
  if (key == 'Enter') return field.performAction(.done);
  final TextEditingValue(:text, :selection) = field.textEditingValue;
  if (!selection.isValid) return;
  final TextSelection(:start, :end) = selection;
  final from = key == 'Backspace' && selection.isCollapsed && start > 0
      ? start - 1
      : start;
  final ahead = key == 'Delete' && selection.isCollapsed && end < text.length;
  if (character == null && key != 'Backspace' && key != 'Delete') return;
  _write(
    field,
    text.replaceRange(from, ahead ? end + 1 : end, character ?? ''),
    from + (character ?? '').length,
  );
}

void _write(EditableTextState field, String text, int caret) =>
    field.userUpdateTextEditingValue(
      TextEditingValue(
        text: text,
        selection: .collapsed(offset: caret),
      ),
      .keyboard,
    );

bool _heard(FocusNode? focused, KeyEvent event) {
  for (var node = focused; node != null; node = node.parent) {
    final result = node.onKeyEvent?.call(node, event);
    if (result != null && result != .ignored) return true;
  }
  return false;
}

void typeText(String text) {
  final field = _fieldOf(FocusManager.instance.primaryFocus);
  if (field == null) throw 'No text field has the focus.';
  _write(field, text, text.length);
}
