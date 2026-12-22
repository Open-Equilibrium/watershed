import 'dart:math';

import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import 'lines.dart';

class LineInput with TextInputClient {
  LineInput({
    required this.read,
    required this.write,
    required this.lines,
    required this.closed,
  });

  final TextEditingValue Function() read;
  final void Function(TextEditingValue value, TextChange? change) write;
  final Lines Function() lines;
  final VoidCallback closed;

  int? window;
  TextInputConnection? _connection;
  var _sent = TextEditingValue.empty;
  var _from = 0;

  bool get open => _connection?.attached ?? false;

  bool get _composing =>
      _sent.composing.isValid && !_sent.composing.isCollapsed;

  void attach(TextInputConfiguration configuration) {
    if (open) return;
    _sent = _windowed(read());
    _connection = TextInput.attach(this, configuration)
      ..setEditingState(_sent)
      ..show();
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
    _sent = _windowed(read());
    _connection!.setEditingState(_sent);
  }

  void sync() {
    if (!open) return;
    final value = read();
    final kept = _composing && value.composing.isValid
        ? _shown(value, _from, _from + _sent.text.length)
        : null;
    final next = kept ?? _windowed(value);
    if (next == _sent) return;
    _sent = next;
    _connection!.setEditingState(next);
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

  TextEditingValue _windowed(TextEditingValue value) {
    final text = value.text;
    final window = this.window;
    if (window == null || text.length <= window) {
      _from = 0;
      return _shown(value, 0, text.length);
    }
    final caret = value.selection.isValid ? value.selection.extentOffset : 0;
    final margin = window ~/ 4;
    final to = _from + _sent.text.length;
    if (_from <= text.length &&
        to <= text.length &&
        _sent.text.isNotEmpty &&
        to - _from <= window * 2 &&
        (_from == 0 || caret - _from >= margin) &&
        (to == text.length || to - caret >= margin)) {
      return _shown(value, _from, to);
    }
    _from = _edge(text, max(0, caret - window ~/ 2));
    return _shown(
      value,
      _from,
      _edge(text, min(text.length, caret + window ~/ 2)),
    );
  }

  int _edge(String text, int at) {
    if (at <= 0 || at >= text.length) return at;
    final lines = this.lines();
    final line = lines.lineAt(at);
    final start = lines.startOf(line);
    if (at - start < window! ~/ 4) return start;
    final boundary = CharacterBoundary(
      text.substring(start, min(lines.endOf(line), at + 64)),
    );
    return start + (boundary.getLeadingTextBoundaryAt(at - start) ?? 0);
  }

  TextEditingValue _shown(TextEditingValue value, int from, int to) {
    final TextEditingValue(:text, :selection, :composing) = value;
    to = min(to, text.length);
    int within(int at) => at.clamp(from, to) - from;
    return TextEditingValue(
      text: from == 0 && to == text.length ? text : text.substring(from, to),
      selection: selection.isValid
          ? selection.copyWith(
              baseOffset: within(selection.baseOffset),
              extentOffset: within(selection.extentOffset),
            )
          : selection,
      composing:
          composing.isValid && composing.start >= from && composing.end <= to
          ? TextRange(start: composing.start - from, end: composing.end - from)
          : TextRange.empty,
    );
  }

  @override
  void updateEditingValue(TextEditingValue value) {
    final sent = _sent;
    if (value == sent) return;
    final now = read();
    if (value.text == sent.text) {
      _sent = value;
      write(
        now.copyWith(
          selection: value.selection == sent.selection
              ? now.selection
              : _moved(value.selection),
          composing: _range(value.composing),
        ),
        null,
      );
      return sync();
    }
    final change = _change(now, sent, value);
    if (now.selection.isValid && change.start < _from) _from = change.start;
    _sent = value;
    write(
      TextEditingValue(
        text: now.text.replaceRange(
          change.start,
          change.start + change.removed.length,
          change.inserted,
        ),
        selection: _moved(value.selection),
        composing: _range(value.composing),
      ),
      change,
    );
    sync();
  }

  TextChange _change(
    TextEditingValue now,
    TextEditingValue sent,
    TextEditingValue value,
  ) {
    final selected = sent.selection;
    final text = value.text;
    if (selected.isValid && !now.selection.isCollapsed) {
      final before = sent.text.substring(0, selected.start);
      final after = sent.text.substring(selected.end);
      if (text.length >= before.length + after.length &&
          text.startsWith(before) &&
          text.endsWith(after)) {
        final TextSelection(:start, :end) = now.selection;
        return (
          start: start,
          removed: now.text.substring(start, end),
          inserted: text.substring(before.length, text.length - after.length),
        );
      }
    }
    final change = changeBetween(sent.text, text, value.selection.extentOffset);
    return (
      start: _from + change.start,
      removed: change.removed,
      inserted: change.inserted,
    );
  }

  TextSelection _moved(TextSelection selection) => selection.isValid
      ? selection.copyWith(
          baseOffset: selection.baseOffset + _from,
          extentOffset: selection.extentOffset + _from,
        )
      : selection;

  TextRange _range(TextRange range) => range.isValid
      ? TextRange(start: range.start + _from, end: range.end + _from)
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
