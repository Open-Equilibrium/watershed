import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

const _physical = {
  'Space': PhysicalKeyboardKey.space,
  'Enter': PhysicalKeyboardKey.enter,
  'Escape': PhysicalKeyboardKey.escape,
  'Tab': PhysicalKeyboardKey.tab,
  'Backspace': PhysicalKeyboardKey.backspace,
  'ArrowLeft': PhysicalKeyboardKey.arrowLeft,
  'ArrowRight': PhysicalKeyboardKey.arrowRight,
  'ArrowUp': PhysicalKeyboardKey.arrowUp,
  'ArrowDown': PhysicalKeyboardKey.arrowDown,
};

const _logical = {
  'Space': LogicalKeyboardKey.space,
  'Enter': LogicalKeyboardKey.enter,
  'Escape': LogicalKeyboardKey.escape,
  'Tab': LogicalKeyboardKey.tab,
  'Backspace': LogicalKeyboardKey.backspace,
  'ArrowLeft': LogicalKeyboardKey.arrowLeft,
  'ArrowRight': LogicalKeyboardKey.arrowRight,
  'ArrowUp': LogicalKeyboardKey.arrowUp,
  'ArrowDown': LogicalKeyboardKey.arrowDown,
};

(KeyDownEvent, KeyUpEvent) _events(String name) {
  if (name.length != 1 && !_logical.containsKey(name)) {
    throw 'Unknown key: $name. Use one letter or ${_logical.keys.join(', ')}.';
  }
  final letter = name.toLowerCase().codeUnitAt(0);
  final logical = _logical[name] ?? LogicalKeyboardKey(letter);
  final physical =
      _physical[name] ??
      (letter >= 0x61 && letter <= 0x7a
          ? PhysicalKeyboardKey(0x70004 + letter - 0x61)
          : const PhysicalKeyboardKey(0));
  final time = Duration(milliseconds: DateTime.now().millisecondsSinceEpoch);
  final written = name.length == 1 ? name : null;
  return (
    KeyDownEvent(
      physicalKey: physical,
      logicalKey: logical,
      character: name == 'Space' ? ' ' : written,
      timeStamp: time,
    ),
    KeyUpEvent(physicalKey: physical, logicalKey: logical, timeStamp: time),
  );
}

void pressKey(String name) {
  final (down, up) = _events(name);
  final focused = FocusManager.instance.primaryFocus;
  if (name == 'Tab') {
    if (!_heard(focused, down)) focused?.nextFocus();
    _heard(focused, up);
    return;
  }
  if (focused == null || focused is FocusScopeNode) {
    throw 'Nothing has the focus for the key $name. Click an element first, or press Tab.';
  }
  if (!_heard(focused, down)) _edit(_fieldOf(focused), name, down.character);
  _heard(FocusManager.instance.primaryFocus, up);
}

EditableTextState? _fieldOf(FocusNode? focused) =>
    focused?.context?.findAncestorStateOfType<EditableTextState>();

void _edit(EditableTextState? field, String key, String? character) {
  if (field == null) return;
  if (key == 'Enter') return field.performAction(TextInputAction.done);
  final TextEditingValue(:text, :selection) = field.textEditingValue;
  if (!selection.isValid) return;
  final TextSelection(:start, :end) = selection;
  final from = key == 'Backspace' && selection.isCollapsed && start > 0
      ? start - 1
      : start;
  if (character == null && key != 'Backspace') return;
  _write(
    field,
    text.replaceRange(from, end, character ?? ''),
    from + (character ?? '').length,
  );
}

void _write(EditableTextState field, String text, int caret) =>
    field.userUpdateTextEditingValue(
      TextEditingValue(
        text: text,
        selection: TextSelection.collapsed(offset: caret),
      ),
      SelectionChangedCause.keyboard,
    );

bool _heard(FocusNode? focused, KeyEvent event) {
  for (var node = focused; node != null; node = node.parent) {
    final result = node.onKeyEvent?.call(node, event);
    if (result != null && result != KeyEventResult.ignored) return true;
  }
  return false;
}

void typeText(String text) {
  final field = _fieldOf(FocusManager.instance.primaryFocus);
  if (field == null) throw 'No text field has the focus.';
  _write(field, text, text.length);
}
