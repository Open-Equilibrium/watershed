import 'dart:math';

import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import 'lines.dart';

typedef _Part = ({TextEditingValue value, int from});

class LineInput with TextInputClient {
  static const _remembered = 8;
  static const _small = 16;

  LineInput({required this.read, required this.write, required this.closed});

  final TextEditingValue Function() read;
  final void Function(TextEditingValue value, TextChange? change) write;
  final VoidCallback closed;

  int? window;
  TextInputConnection? _connection;
  final _known = <_Part>[(value: TextEditingValue.empty, from: 0)];

  TextEditingValue get _sent => _known.last.value;
  int get _from => _known.last.from;

  bool get open => _connection?.attached ?? false;

  bool get _composing =>
      _sent.composing.isValid && !_sent.composing.isCollapsed;

  void attach(TextInputConfiguration configuration) {
    if (open) return;
    _connection = TextInput.attach(this, configuration);
    restart();
    _connection!.show();
  }

  void configure(TextInputConfiguration configuration) {
    if (open) _connection!.updateConfig(configuration);
  }

  void detach() {
    if (open) _connection!.close();
    _connection = null;
  }

  void restart() {
    if (!open) return;
    final part = _windowed(read());
    _known.clear();
    _send(part);
  }

  void sync() {
    if (!open) return;
    final value = read();
    final part = _composing && value.composing.isValid
        ? _part(value, _from, _from + _sent.text.length)
        : _windowed(value);
    part.value == _sent ? _keep(part) : _send(part);
  }

  void _send(_Part part) {
    _keep(part);
    _connection!.setEditingState(part.value);
  }

  void _keep(_Part part) {
    if (_known.lastOrNull == part) return;
    if (window == null) _known.clear();
    _known.add(part);
    if (_known.length > _remembered) _known.removeAt(0);
  }

  void place({
    required Size size,
    required Matrix4 transform,
    required Rect caret,
    required Rect composing,
  }) {
    if (!open) return;
    _connection!
      ..setEditableSizeAndTransform(size, transform)
      ..setCaretRect(caret)
      ..setComposingRect(composing);
  }

  _Part _windowed(TextEditingValue value) {
    final length = value.text.length;
    final window = this.window;
    if (window == null || length <= window) return _part(value, 0, length);
    final caret = value.selection.isValid ? value.selection.extentOffset : 0;
    final margin = window ~/ 4;
    final from = _from;
    final to = from + _sent.text.length;
    if (_sent.text.isNotEmpty &&
        to <= length &&
        to - from <= window * 2 &&
        (from == 0 || caret - from >= margin) &&
        (to == length || to - caret >= margin)) {
      return _part(value, from, to);
    }
    return _part(value, caret - window ~/ 2, caret + window ~/ 2);
  }

  _Part _part(TextEditingValue value, int from, int to) {
    final TextEditingValue(:text, :selection, :composing) = value;
    from = _around(text, from).stringBeforeLength;
    final last = _around(text, to);
    to = last.stringBeforeLength + last.current.length;
    int within(int at) => at.clamp(from, to) - from;
    return (
      from: from,
      value: TextEditingValue(
        text: text.substring(from, to),
        selection: selection.isValid
            ? selection.copyWith(
                baseOffset: within(selection.baseOffset),
                extentOffset: within(selection.extentOffset),
              )
            : selection,
        composing:
            composing.isValid && composing.start >= from && composing.end <= to
            ? TextRange(
                start: composing.start - from,
                end: composing.end - from,
              )
            : TextRange.empty,
      ),
    );
  }

  static CharacterRange _around(String text, int at) =>
      CharacterRange.at(text, at.clamp(0, text.length));

  @override
  void updateEditingValue(TextEditingValue value) {
    if (value == _sent) return;
    final now = read();
    final (:part, :change) = _understood(now, value);
    if (part == null) return _send(_windowed(now));
    final late = part != _known.last;
    final from = change != null && now.selection.isValid
        ? min(part.from, change.start)
        : part.from;
    _keep((value: value, from: from));
    write(
      TextEditingValue(
        text: change == null
            ? now.text
            : now.text.replaceRange(
                change.start,
                change.start + change.removed.length,
                change.inserted,
              ),
        selection: change == null && value.selection == part.value.selection
            ? now.selection
            : _moved(value.selection, from),
        composing: _range(value.composing, from),
      ),
      change,
    );
    if (!open) return;
    late && _sent == value ? _send(_windowed(read())) : sync();
  }

  ({_Part? part, TextChange? change}) _understood(
    TextEditingValue now,
    TextEditingValue value,
  ) {
    final last = _known.last;
    if (value.text == last.value.text) return (part: last, change: null);
    if (_overSelection(now, value) case final change?) {
      return (part: last, change: change);
    }
    var part = last;
    var change = _between(last, value);
    if (_size(change) > _small) {
      for (final other in _known.reversed.skip(1)) {
        if (!now.text.startsWith(other.value.text, other.from)) continue;
        final found = _between(other, value);
        if (_size(found) < _size(change)) (part, change) = (other, found);
      }
      final composed = _range(part.value.composing, part.from);
      final end = change.start + change.removed.length;
      if (window case final window?
          when now.text.length > window &&
              change.removed.length > window ~/ 2 &&
              (change.start < composed.start || end > composed.end)) {
        return (part: null, change: null);
      }
    }
    return (part: part, change: _size(change) == 0 ? null : change);
  }

  static int _size(TextChange change) =>
      change.removed.length + change.inserted.length;

  TextChange _between(_Part part, TextEditingValue value) {
    final change = changeBetween(
      part.value.text,
      value.text,
      value.selection.extentOffset,
    );
    return (
      start: part.from + change.start,
      removed: change.removed,
      inserted: change.inserted,
    );
  }

  TextChange? _overSelection(TextEditingValue now, TextEditingValue value) {
    final TextEditingValue(text: sent, selection: selected) = _sent;
    if (!selected.isValid || now.selection.isCollapsed) return null;
    final before = selected.start;
    final after = sent.length - selected.end;
    final text = value.text;
    if (text.length < before + after ||
        !text.startsWith(sent.substring(0, before)) ||
        !text.endsWith(sent.substring(selected.end))) {
      return null;
    }
    return (
      start: now.selection.start,
      removed: now.selection.textInside(now.text),
      inserted: text.substring(before, text.length - after),
    );
  }

  TextSelection _moved(TextSelection selection, int from) => selection.isValid
      ? selection.copyWith(
          baseOffset: selection.baseOffset + from,
          extentOffset: selection.extentOffset + from,
        )
      : selection;

  TextRange _range(TextRange range, int from) => range.isValid
      ? TextRange(start: range.start + from, end: range.end + from)
      : TextRange.empty;

  @override
  TextEditingValue get currentTextEditingValue => _sent;

  @override
  AutofillScope? get currentAutofillScope => null;

  @override
  void performAction(TextInputAction action) {}

  @override
  void performPrivateCommand(String action, Map<String, dynamic> data) {}

  @override
  void performSelector(String selectorName) {
    final intent = intentForMacOSSelector(selectorName);
    final context = primaryFocus?.context;
    if (intent != null && context != null) Actions.invoke(context, intent);
  }

  @override
  void updateFloatingCursor(RawFloatingCursorPoint point) {}

  @override
  void showAutocorrectionPromptRect(int start, int end) {}

  @override
  void connectionClosed() {
    if (!open) return;
    _connection!.connectionClosedReceived();
    _connection = null;
    closed();
  }
}

TextChange changeBetween(String before, String now, int caret) {
  final shorter = min(before.length, now.length);
  var end = 0;
  final most = caret >= 0 ? min(shorter, now.length - caret) : shorter;
  while (end < most &&
      before.codeUnitAt(before.length - 1 - end) ==
          now.codeUnitAt(now.length - 1 - end)) {
    end++;
  }
  var start = 0;
  while (start < shorter - end &&
      before.codeUnitAt(start) == now.codeUnitAt(start)) {
    start++;
  }
  while (end < shorter - start &&
      before.codeUnitAt(before.length - 1 - end) ==
          now.codeUnitAt(now.length - 1 - end)) {
    end++;
  }
  return (
    start: start,
    removed: before.substring(start, before.length - end),
    inserted: now.substring(start, now.length - end),
  );
}
