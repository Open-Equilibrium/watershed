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

  bool get composing => _value.composing.isValid && _value.text.isNotEmpty;

  void _listen() {
    if (!plainInsertions || focus.hasPrimaryFocus == (_connection != null))
      return;
    if (_connection case final open?) {
      _connection = null;
      _value = .empty;
      return open.close();
    }
    _connection = TextInput.attach(
      this,
      TextInputConfiguration(viewId: View.of(focus.context!).viewId),
    )..show();
  }

  @override
  void updateEditingValue(TextEditingValue value) {
    _value = value;
    if (composing || value.text.isEmpty) return;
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
