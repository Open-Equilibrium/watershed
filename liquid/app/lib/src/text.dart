import 'dart:io';

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter_rust_bridge/flutter_rust_bridge.dart'
    show AnyhowException;

String get thisMacName =>
    defaultTargetPlatform == .linux || defaultTargetPlatform == .windows
    ? 'This computer'
    : 'This Mac';

const notOnLinux = 'Liquid cannot show this on Linux yet.';

const waylandRequired = 'This preview needs Wayland. It cannot run under X11.';

String? webStopped(Object? why) => switch (why) {
  'crash' => 'The web page stopped working.',
  'memory' => 'Closed, because it used too much memory.',
  _ => null,
};

mixin OwnsText<T extends StatefulWidget> on State<T> {
  TextEditingController get input;

  @override
  void dispose() {
    input.dispose();
    super.dispose();
  }
}

bool writeText(TextEditingController controller, TextEditingValue value) {
  if (controller.text != value.text) {
    controller.value = value;
    return true;
  }
  if (value.selection.isValid) controller.selection = value.selection;
  return false;
}

TextEditingController adoptController(
  TextEditingController previous, {
  VoidCallback? listener,
  TextEditingController Function(TextEditingValue value)? create,
}) {
  if (listener != null) previous.removeListener(listener);
  final fresh = (create ?? TextEditingController.fromValue)(previous.value);
  if (listener != null) fresh.addListener(listener);
  WidgetsBinding.instance.addPostFrameCallback((_) => previous.dispose());
  return fresh;
}

class EntryText() extends TextEditingController {
  bool edited = false;

  void begin(String text, {bool edited = false}) {
    value = TextEditingValue(
      text: text,
      selection: .collapsed(offset: text.length),
    );
    this.edited = edited;
  }

  @override
  set value(TextEditingValue next) {
    if (next.text != text) edited = true;
    super.value = next;
  }
}

Size measureText(String text, TextStyle style, TextScaler scaler) {
  final painter = TextPainter(
    text: TextSpan(text: text, style: style),
    textDirection: .ltr,
    textScaler: scaler,
  )..layout();
  final size = painter.size;
  painter.dispose();
  return size;
}

Widget composingField(TextEditingController controller, Widget field) => Focus(
  canRequestFocus: false,
  skipTraversal: true,
  onKeyEvent: (_, _) => controller.value.composing.isCollapsed
      ? .ignored
      : .skipRemainingHandlers,
  child: field,
);

KeyEventResult beforeFrame(TextEditingController draft, KeyEvent event) {
  final typed = event.character;
  if (event.logicalKey == .backspace && draft.value.composing.isCollapsed) {
    draft.value = textAtEnd(draft.text.characters.skipLast(1).toString());
  } else if (typed != null && printableKey(typed)) {
    draft.value = textAtEnd(draft.text + typed);
  } else {
    return .ignored;
  }
  return .handled;
}

bool printableKey(String typed) =>
    typed.isNotEmpty &&
    typed.codeUnitAt(0) >= 0x20 &&
    typed.codeUnitAt(0) != 0x7f;

TextEditingValue textAtEnd(String text) => TextEditingValue(
  text: text,
  selection: .collapsed(offset: text.length),
);

String messageOf(Object error) {
  final text = switch (error) {
    AnyhowException() => error.message,
    FileSystemException() => error.message,
    _ => '$error',
  };
  return text.endsWith('.') ? text : '$text.';
}

String countOf(int count, String one) => '$count $one${count == 1 ? '' : 's'}';
