import 'dart:math';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import 'lines.dart';
import 'text_change.dart';

typedef _Part = ({TextEditingValue value, int from, TextSelection chosen});
typedef _Edit = ({int start, int end, String inserted});

class _State(final int sending, var _Part part) {
  var over = false;
}

class LineInput({
  required final TextEditingValue Function() read,
  required final void Function(TextEditingValue value, TextChange? change)
  write,
  required final VoidCallback closed,
}) with TextInputClient, DeltaTextInputClient {
  static const _remembered = 8;

  int? window;
  TextInputConnection? _connection;
  final _known = <_State>[];
  var _sent = TextEditingValue.empty;
  var _cut = const TextRange.collapsed(0);
  var _replying = false;
  var _sendings = 0;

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
    for (final state in _known) {
      final (:value, :from, :chosen) = state.part;
      state.part = (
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
    if (again || part.value != _sent) {
      _send(part);
      return;
    }
    _cut = _reach(part);
    _known.last.part = part;
  }

  Future<void> _send(_Part part) async {
    _sent = part.value;
    _cut = _reach(part);
    final sending = ++_sendings;
    _known.add(_State(sending, part));
    if (_known.length > _remembered) _known.removeAt(0);
    await SystemChannels.textInput.invokeMethod<void>(
      'TextInput.setEditingState',
      part.value.toJSON(),
    );
    _known.removeWhere((state) => state.sending < sending);
  }

  void _endComposition() {
    for (final state in _known) {
      state.over = _filled(state.part.value.composing);
    }
  }

  void _refuse(TextRange composing) {
    if (!_filled(composing)) {
      _endComposition();
      final now = read();
      if (now.composing.isValid) {
        _apply(now.copyWith(composing: .empty), null);
      }
    }
    if (open) _send(_fresh(read()));
  }

  void _apply(TextEditingValue next, TextChange? change) {
    _replying = true;
    try {
      write(next, change);
    } finally {
      _replying = false;
    }
  }

  bool _doubled(_Part part, String text) =>
      part.value.text.length < text.length &&
      _known.any(
        (other) =>
            other.part.from != part.from &&
            other.part.value.text == part.value.text,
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
            : .empty,
      ),
    );
  }

  static CharacterRange _around(String text, int at) =>
      .at(text, at.clamp(0, text.length));

  static String _sendable(String text) =>
      text.replaceAll('\x00', '\uFFFD').replaceAll('\uFEFF', '\uFFFD');

  @override
  void updateEditingValueWithDeltas(List<TextEditingDelta> deltas) {
    for (final delta in deltas) {
      if (!open) return;
      final meant = _meant(delta);
      if (meant == null) return _refuse(deltas.last.composing);
      final (:first, :at) = meant;
      final _State(part: (value: before, from: _, chosen: _), :over) =
          _known[at];
      if (_dropsSelection(before, delta)) {
        final part = _known[at].part;
        _known[at].part = (
          value: before.copyWith(selection: delta.selection),
          from: part.from,
          chosen: part.chosen,
        );
        continue;
      }
      final edit = _editOf(before, delta);
      if (edit != null && over) {
        return _refuse(deltas.last.composing);
      }
      _reply(
        at,
        edit,
        TextEditingValue(
          text: _applied(before.text, edit),
          selection: delta.selection,
          composing: delta.composing,
        ),
        first: first,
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
    } else if (over >= 0 &&
        over >= selection.start &&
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

  ({int first, int at})? _meant(TextEditingDelta delta) {
    final now = read().text;
    final alike = [
      for (final (index, state) in _known.indexed)
        if (state.part.value.text == delta.oldText) index,
    ];
    if (alike.isEmpty) return null;
    final fitting = alike.length == 1
        ? alike
        : [
            for (final index in alike)
              if (_fits(_known[index].part.value, delta)) index,
          ];
    final at = fitting.lastOrNull ?? alike.last;
    final part = _known[at].part;
    final TextRange(:start, :end) = _reach(part);
    if (end > now.length ||
        _sendable(now.substring(start, end)) != delta.oldText ||
        _doubled(part, now)) {
      return null;
    }
    return (first: fitting.firstOrNull ?? alike.first, at: at);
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

  static bool get _plainInsertions =>
      defaultTargetPlatform == .linux || defaultTargetPlatform == .windows;

  static bool _dropsSelection(
    TextEditingValue before,
    TextEditingDelta delta,
  ) =>
      _plainInsertions &&
      delta is TextEditingDeltaNonTextUpdate &&
      !delta.composing.isValid &&
      _filled(before.selection) &&
      delta.selection.isCollapsed &&
      delta.selection.start == before.selection.start;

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
      TextEditingDeltaInsertion(:final insertionOffset, :final textInserted)
          when _plainInsertions &&
              !_filled(marked) &&
              _filled(selection) &&
              insertionOffset == selection.start =>
        (start: selection.start, end: selection.end, inserted: textInserted),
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

  void _reply(int at, _Edit? edit, TextEditingValue value, {int? first}) {
    final _State(:sending, :part) = _known[at];
    first ??= at;
    final crossed = first < _known.length - 1;
    final now = read();
    final (value: before, :from, :chosen) = part;
    final stayed = _alike(now.selection, chosen);
    TextChange? change;
    if (edit != null) {
      final whole =
          before.selection.isValid &&
          edit.start == before.selection.start &&
          edit.end == before.selection.end;
      final cut = whole && chosen.end - chosen.start > edit.end - edit.start;
      if (cut && !stayed) return _refuse(value.composing);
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
          : .empty,
    );
    _known.removeRange(0, first + 1);
    if (!_filled(value.composing)) _endComposition();
    _apply(next, change);
    if (!open) return;
    final after = (value: value, from: place, chosen: selection);
    _known.insert(0, _State(sending, after));
    if (!crossed) {
      _sent = value;
      _cut = _reach(after);
    }
    _settle(again: first < at);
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
