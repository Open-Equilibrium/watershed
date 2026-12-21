import 'package:flutter/gestures.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:liquid/src/workspace/css/css_box.dart';
import 'package:liquid/src/workspace/css/css_kinds.dart';
import 'package:liquid/src/workspace/css/css_view.dart';
import 'package:liquid/src/workspace/css/css_words.dart';

const _mouse = PointerDeviceKind.mouse;

String _plain(String words) =>
    words.toLowerCase().replaceAll(RegExp(r'\s+'), ' ').trim();

Offset Function() targetOf(CssViewState view, String wanted) {
  bool acts(Box box) =>
      box.isWidget ||
      box.tag == 'button' ||
      [
        'onClick',
        'onPointerDown',
        'onKeyDown',
      ].any((name) => box.handler(name) != null);
  final all = view.scene.root!.all.where((box) => !box.isText).toList();
  Box? named(bool Function(String said) fits) {
    final found = all.where((box) => fits(_plain(labelOf(box)))).toList();
    return found.reversed.where(acts).firstOrNull ?? found.reversed.firstOrNull;
  }

  final words = _plain(wanted);
  final box = wanted.startsWith('.')
      ? all.where(acts).elementAtOrNull(int.parse(wanted.substring(1)))
      : named((said) => said == words) ??
            named((said) => said.startsWith(words)) ??
            named((said) => said.contains(words));
  if (box == null) {
    final names = {
      for (final box in all.where(acts))
        if (labelOf(box) case final name when name.isNotEmpty) '“$name”',
    };
    throw 'No element is called “$wanted”. These react: ${names.join(', ')}.';
  }
  return () => (view.context.findRenderObject()! as RenderBox).localToGlobal(
    view.elements.place(view.input.now(box)).center,
  );
}

void _send(PointerEvent event) =>
    GestureBinding.instance.handlePointerEvent(event);

void movePointer(Offset at) =>
    _send(PointerHoverEvent(position: at, kind: _mouse));

void clickAt(Offset at) {
  movePointer(at);
  _send(PointerDownEvent(position: at, kind: _mouse, buttons: kPrimaryButton));
  _send(PointerUpEvent(position: at, kind: _mouse));
}

Future<void> dragFrom(Offset from, Offset by) async {
  const steps = 12;
  movePointer(from);
  _send(
    PointerDownEvent(position: from, kind: _mouse, buttons: kPrimaryButton),
  );
  for (var step = 1; step <= steps; step++) {
    await WidgetsBinding.instance.endOfFrame;
    _send(
      PointerMoveEvent(
        position: from + by * (step / steps),
        delta: by / steps.toDouble(),
        kind: _mouse,
        buttons: kPrimaryButton,
      ),
    );
  }
  await WidgetsBinding.instance.endOfFrame;
  _send(PointerUpEvent(position: from + by, kind: _mouse));
}

void scrollAt(Offset at, double by) {
  movePointer(at);
  _send(
    PointerScrollEvent(position: at, kind: _mouse, scrollDelta: Offset(0, by)),
  );
}

void typeText(String text) {
  final focused = FocusManager.instance.primaryFocus?.context;
  final field = focused?.findAncestorStateOfType<EditableTextState>();
  if (field == null) throw 'No text field has the focus.';
  field.userUpdateTextEditingValue(
    TextEditingValue(
      text: text,
      selection: TextSelection.collapsed(offset: text.length),
    ),
    SelectionChangedCause.keyboard,
  );
}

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

Future<void> pressKey(CssViewState view, String name) async {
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
  final down = KeyDownEvent(
    physicalKey: physical,
    logicalKey: logical,
    character: name == 'Space' ? ' ' : (name.length == 1 ? name : null),
    timeStamp: time,
  );
  final up = KeyUpEvent(
    physicalKey: physical,
    logicalKey: logical,
    timeStamp: time,
  );
  if (!_pressed(down)) {
    final box = view.scene.root!.all.firstWhere(
      (box) => box.handler('onKeyDown') != null,
      orElse: () => throw 'No element listens to keys.',
    );
    view.input
      ..key(box, down)
      ..key(box, up);
    return;
  }
  _pressed(up);
}

bool _pressed(KeyEvent event) {
  final focused = FocusManager.instance.primaryFocus;
  if (focused == null || focused is FocusScopeNode) return false;
  for (FocusNode? node = focused; node != null; node = node.parent) {
    final result = node.onKeyEvent?.call(node, event);
    if (result != null && result != KeyEventResult.ignored) return true;
  }
  if (event is KeyDownEvent) {
    if (event.logicalKey == LogicalKeyboardKey.tab) focused.nextFocus();
    if (event.logicalKey == LogicalKeyboardKey.enter) {
      focused.context
          ?.findAncestorStateOfType<EditableTextState>()
          ?.performAction(TextInputAction.done);
    }
  }
  return true;
}
