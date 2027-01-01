import 'package:flutter/foundation.dart' show defaultTargetPlatform;
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import 'line_input.dart' show plainInsertions;

class FirstLetters({
  required final FocusNode focus,
  required final ValueChanged<String> onText,
}) with TextInputClient {
  this {
    focus.addListener(_listen);
  }

  TextInputConnection? _connection;
  var _value = TextEditingValue.empty;

  var _accented = false;

  bool get _composing => _value.composing.isValid && _value.text.isNotEmpty;

  bool takes(KeyEvent event) {
    if (_connection == null || _composing) return _composing;
    if (event is! KeyDownEvent || _modifiers.contains(event.logicalKey)) {
      return _accented;
    }
    final followed = _accented;
    _accented = _isDead(event);
    return followed || _accented;
  }

  static final _modifiers = {
    ...LogicalKeyboardKey.expandSynonyms({.shift, .alt, .control}),
    LogicalKeyboardKey.altGraph,
  };

  static bool _isDead(KeyDownEvent event) =>
      event.character == null &&
      event.logicalKey.keyId < LogicalKeyboardKey.unprintablePlane &&
      !HardwareKeyboard.instance.isControlPressed &&
      !HardwareKeyboard.instance.isMetaPressed &&
      !HardwareKeyboard.instance.isAltPressed;

  void _listen() {
    if (!plainInsertions && defaultTargetPlatform != TargetPlatform.macOS) {
      return;
    }
    if (focus.hasPrimaryFocus && _connection?.attached == true) return;
    if (_connection case final open?) {
      _connection = null;
      _value = .empty;
      _accented = false;
      open.close();
    }
    if (!focus.hasPrimaryFocus) return;
    _connection =
        TextInput.attach(
            this,
            TextInputConfiguration(viewId: View.of(focus.context!).viewId),
          )
          ..setEditingState(_value)
          ..show();
  }

  @override
  void updateEditingValue(TextEditingValue value) {
    _value = value;
    _accented = false;
    if (_composing || value.text.isEmpty) return;
    _value = .empty;
    _connection?.setEditingState(_value);
    onText(value.text);
  }

  void dispose() {
    focus.removeListener(_listen);
    _connection?.close();
  }

  @override
  TextEditingValue get currentTextEditingValue => _value;

  @override
  AutofillScope? get currentAutofillScope => null;

  @override
  void performAction(TextInputAction action) {}

  @override
  void performPrivateCommand(String action, Map<String, dynamic> data) {}

  @override
  void updateFloatingCursor(RawFloatingCursorPoint point) {}

  @override
  void showAutocorrectionPromptRect(int start, int end) {}

  @override
  void connectionClosed() => _connection = null;
}
