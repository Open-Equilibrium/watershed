import 'package:flutter/material.dart';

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

Size measureText(String text, TextStyle style, TextScaler scaler) {
  final painter = TextPainter(
    text: TextSpan(text: text, style: style),
    textDirection: TextDirection.ltr,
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
      ? KeyEventResult.ignored
      : KeyEventResult.skipRemainingHandlers,
  child: field,
);

TextEditingValue textAtEnd(String text) => TextEditingValue(
  text: text,
  selection: TextSelection.collapsed(offset: text.length),
);
