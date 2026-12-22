import 'dart:math';

import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import 'lines.dart';

typedef _Part = ({TextEditingValue value, int from, TextSelection chosen});
typedef _Edit = ({int start, int end, String inserted});

class LineInput with TextInputClient, DeltaTextInputClient {
  static const _remembered = 8;
  static final _unsendable = RegExp('[\x00\uFEFF]');

  LineInput({required this.read, required this.write, required this.closed});

  final TextEditingValue Function() read;
  final void Function(TextEditingValue value, TextChange? change) write;
  final VoidCallback closed;

  int? window;
  TextInputConnection? _connection;
  final _known = <_Part>[];
  var _sent = TextEditingValue.empty;
  var _cut = const TextRange.collapsed(0);
  var _replying = false;

  bool get open => _connection?.attached ?? false;

  void attach(TextInputConfiguration configuration) {
    if (open) return;
    _connection = TextInput.attach(
      this,
      configuration.copyWith(enableDeltaModel: true),
    );
    restart();
    _connection!.show();
  }

  void configure(TextInputConfiguration configuration) {
    if (open) {
      _connection!.updateConfig(configuration.copyWith(enableDeltaModel: true));
    }
  }

  void detach() {
    if (open) _connection!.close();
    _connection = null;
  }

  void restart() {
    if (!open) return;
    _known.clear();
    _send(_fresh(read()));
  }

  void sync([TextChange? change]) {
    if (!open) return;
    if (change != null) _follow(change);
    if (!_replying) _settle();
  }

  void _follow(TextChange change) {
    for (final (index, (:value, :from, :chosen)) in _known.indexed) {
      _known[index] = (
        value: value,
        from: _after(change, from),
        chosen: _chosenAfter(change, chosen),
      );
    }
    _cut = TextRange(
      start: _after(change, _cut.start),
      end: _after(change, _cut.end),
    );
  }

  static int _after(TextChange change, int at) {
    final (:start, :removed, :inserted) = change;
    if (at >= start + removed.length) {
      return at + inserted.length - removed.length;
    }
    return min(at, start);
  }

  static TextSelection _chosenAfter(TextChange change, TextSelection chosen) =>
      chosen.isValid
      ? chosen.copyWith(
          baseOffset: _after(change, chosen.baseOffset),
          extentOffset: _after(change, chosen.extentOffset),
        )
      : chosen;

  void _settle({bool again = false}) {
    final now = read();
    var part = _filled(_sent.composing) && now.composing.isValid
        ? _part(now, _cut.start, _cut.end)
        : _windowed(now);
    if (_doubled(part, now.text)) part = _fresh(now);
    if (again || part.value != _sent) return _send(part);
    _cut = _reach(part);
    if (_known.lastOrNull != part) _remember(part);
  }

  void _send(_Part part) {
    _sent = part.value;
    _cut = _reach(part);
    _remember(part);
    _connection!.setEditingState(part.value);
  }

  void _remember(_Part part) {
    _known.add(part);
    if (_known.length > _remembered) _known.removeAt(0);
  }

  bool _doubled(_Part part, String text) =>
      part.value.text.length < text.length &&
      _known.any(
        (other) =>
            other.from != part.from && other.value.text == part.value.text,
      );

  static TextRange _reach(_Part part) =>
      TextRange(start: part.from, end: part.from + part.value.text.length);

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
    final caret = _caret(value);
    final margin = window ~/ 4;
    final TextRange(start: from, end: to) = _cut;
    if (from < to &&
        to <= length &&
        to - from <= window * 2 &&
        (from == 0 || caret - from >= margin) &&
        (to == length || to - caret >= margin)) {
      return _part(value, from, to);
    }
    return _fresh(value);
  }

  _Part _fresh(TextEditingValue value) {
    final length = value.text.length;
    final window = this.window;
    if (window == null || length <= window) return _part(value, 0, length);
    var reach = window ~/ 2;
    final caret = _caret(value);
    var part = _part(value, caret - reach, caret + reach);
    while (_doubled(part, value.text)) {
      reach++;
      part = _part(value, caret - reach, caret + reach);
    }
    return part;
  }

  static int _caret(TextEditingValue value) =>
      value.selection.isValid ? value.selection.extentOffset : 0;

  static _Part _part(TextEditingValue value, int from, int to) {
    final TextEditingValue(:text, :selection, :composing) = value;
    from = _around(text, from).stringBeforeLength;
    final last = _around(text, to);
    to = last.stringBeforeLength + last.current.length;
    int within(int at) => at.clamp(from, to) - from;
    return (
      from: from,
      chosen: selection,
      value: TextEditingValue(
        text: _sendable(text.substring(from, to)),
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

  static String _sendable(String text) => text.contains(_unsendable)
      ? text.replaceAll(_unsendable, '\uFFFD')
      : text;

  @override
  void updateEditingValueWithDeltas(List<TextEditingDelta> deltas) {
    for (final delta in deltas) {
      if (!open) return;
      final meant = _meant(delta);
      if (meant == null) return _send(_fresh(read()));
      final (:at, :sure) = meant;
      final before = _known[at].value;
      final edit = _editOf(before, delta);
      _reply(
        at,
        edit,
        TextEditingValue(
          text: _applied(before.text, edit),
          selection: delta.selection,
          composing: delta.composing,
        ),
        sure: sure,
      );
    }
  }

  @override
  void updateEditingValue(TextEditingValue value) {
    if (value == _sent) return;
    final TextEditingValue(:text, :selection) = _sent;
    final over = _filled(selection)
        ? value.text.length - selection.textAfter(text).length
        : -1;
    final _Edit? edit;
    if (value.text == text) {
      edit = null;
    } else if (over >= selection.start &&
        value.text.startsWith(selection.textBefore(text)) &&
        value.text.endsWith(selection.textAfter(text))) {
      edit = (
        start: selection.start,
        end: selection.end,
        inserted: value.text.substring(selection.start, over),
      );
    } else {
      final (:start, :removed, :inserted) = changeBetween(
        text,
        value.text,
        value.selection.extentOffset,
      );
      edit = (start: start, end: start + removed.length, inserted: inserted);
    }
    _reply(_known.length - 1, edit, value);
  }

  ({int at, bool sure})? _meant(TextEditingDelta delta) {
    final now = read().text;
    final alike = [
      for (final (index, part) in _known.indexed)
        if (part.value.text == delta.oldText) index,
    ];
    if (alike.isEmpty) return null;
    final fitting = alike.length == 1
        ? alike
        : [
            for (final index in alike)
              if (_fits(_known[index].value, delta)) index,
          ];
    final at = fitting.lastOrNull ?? alike.last;
    final TextRange(:start, :end) = _reach(_known[at]);
    if (end > now.length ||
        _sendable(now.substring(start, end)) != delta.oldText ||
        _doubled(_known[at], now)) {
      return null;
    }
    return (at: at, sure: fitting.length == 1);
  }

  static bool _fits(TextEditingValue before, TextEditingDelta delta) {
    final TextEditingValue(:text, :selection, :composing) = before;
    final after = _applied(text, _editOf(before, delta));
    final range = _filled(composing) ? composing : selection;
    if (!range.isValid) return false;
    final end = after.length - text.length + range.end;
    return end >= range.start &&
        after.startsWith(range.textBefore(text)) &&
        after.endsWith(range.textAfter(text)) &&
        delta.selection.start >= range.start &&
        delta.selection.end <= end &&
        (delta.composing.isValid || delta.selection.start == end);
  }

  static String _applied(String text, _Edit? edit) => edit == null
      ? text
      : text.replaceRange(edit.start, edit.end, edit.inserted);

  static _Edit? _editOf(TextEditingValue before, TextEditingDelta delta) {
    final TextEditingValue(:selection, composing: marked) = before;
    final now = delta.composing;
    if (now.isValid && now.isCollapsed && !delta.selection.isCollapsed) {
      return null;
    }
    if (now.isValid &&
        now.start == marked.start &&
        _filled(marked) &&
        _filled(selection)) {
      final after = delta.apply(before).text;
      final length = now.end - now.start;
      if (after.length ==
          selection.textBefore(before.text).length +
              length +
              selection.textAfter(before.text).length) {
        return (
          start: marked.start,
          end: marked.end,
          inserted: after.substring(selection.start, selection.start + length),
        );
      }
    }
    return switch (delta) {
      TextEditingDeltaInsertion(:final insertionOffset, :final textInserted) =>
        (start: insertionOffset, end: insertionOffset, inserted: textInserted),
      TextEditingDeltaDeletion(:final deletedRange) => (
        start: deletedRange.start,
        end: deletedRange.end,
        inserted: '',
      ),
      TextEditingDeltaReplacement(
        :final replacedRange,
        :final replacementText,
      ) =>
        (
          start: replacedRange.start,
          end: replacedRange.end,
          inserted: replacementText,
        ),
      _ => null,
    };
  }

  void _reply(int at, _Edit? edit, TextEditingValue value, {bool sure = true}) {
    final part = _known[at];
    final crossed = at < _known.length - 1;
    final now = read();
    final (value: before, :from, :chosen) = part;
    final stayed = _alike(now.selection, chosen);
    TextChange? change;
    if (edit != null) {
      final whole =
          _filled(before.selection) &&
          edit.start == before.selection.start &&
          edit.end == before.selection.end;
      final cut = whole && chosen.end - chosen.start > edit.end - edit.start;
      if (cut && !stayed) return _send(_fresh(now));
      final start = cut ? chosen.start : from + edit.start;
      final end = cut ? chosen.end : from + edit.end;
      final removed = now.text.substring(start, end);
      if (removed != edit.inserted) {
        change = (start: start, removed: removed, inserted: edit.inserted);
      }
    }
    final place = change == null ? from : min(from, change.start);
    final selection = edit == null && _alike(value.selection, before.selection)
        ? chosen
        : _moved(value.selection, place);
    final next = TextEditingValue(
      text: change == null
          ? now.text
          : now.text.replaceRange(
              change.start,
              change.start + change.removed.length,
              change.inserted,
            ),
      selection: stayed
          ? selection
          : change == null
          ? now.selection
          : _grown(change, now.selection),
      composing: stayed && value.composing.isValid
          ? TextRange(
              start: value.composing.start + place,
              end: value.composing.end + place,
            )
          : TextRange.empty,
    );
    _known.removeRange(0, at + 1);
    _replying = true;
    try {
      write(next, change);
    } finally {
      _replying = false;
    }
    if (!open) return;
    final after = (value: value, from: place, chosen: selection);
    _known.insert(0, after);
    if (!crossed) {
      _sent = value;
      _cut = _reach(after);
    }
    _settle(again: !sure);
  }

  static bool _filled(TextRange range) => range.isValid && !range.isCollapsed;

  static TextSelection _grown(TextChange change, TextSelection selection) {
    final after = _chosenAfter(change, selection);
    if (!_filled(selection) || selection.start != change.start) return after;
    return selection.baseOffset < selection.extentOffset
        ? after.copyWith(baseOffset: change.start)
        : after.copyWith(extentOffset: change.start);
  }

  static bool _alike(TextSelection a, TextSelection b) =>
      a.baseOffset == b.baseOffset && a.extentOffset == b.extentOffset;

  static TextSelection _moved(TextSelection selection, int from) =>
      selection.isValid
      ? selection.copyWith(
          baseOffset: selection.baseOffset + from,
          extentOffset: selection.extentOffset + from,
        )
      : selection;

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
