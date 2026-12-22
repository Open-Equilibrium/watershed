import 'dart:math';

import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import '../../editing/lines.dart';
import '../citation_text.dart';
import 'code_fences.dart';
import 'inline_markdown.dart';
import 'inline_runs.dart';
import 'list_lines.dart';
import 'markdown_lines.dart';
import 'prompt_chips.dart';

part 'rich_edits.dart';
part 'rich_typing.dart';

class RichDraft extends ChangeNotifier implements TextInputFormatter {
  RichDraft({this.isSkill = _none});

  static bool _none(String name) => false;

  bool Function(String name) isSkill;
  final kinds = MarkdownLines();
  var _lines = Lines('');
  Map<int, LineHold?>? _holds;
  ({String text, int caret, Set<InlineMark> marks})? _carried;
  ({String text, int caret, int line})? _converted;
  int? _apart;
  var _asIs = false;
  var _pasting = false;

  Lines get lines => _lines;

  void follow(Lines lines, LineSplice? splice) {
    _lines = lines;
    kinds.follow(lines, splice);
    final holds = _holds;
    _holds = null;
    if (holds == null) return;
    for (final MapEntry(key: line, value: hold) in holds.entries) {
      if (line < lines.count) kinds.hold(line, hold, lines);
    }
  }

  void caretAt(int? line) {
    for (final waiting in [...kinds.waiting]) {
      if (waiting == line) continue;
      if (MarkdownLine.of(_lines.shown(waiting)).list) {
        kinds.hold(waiting, null, _lines);
        notifyListeners();
      }
    }
  }

  void asIs(VoidCallback write) {
    final before = _asIs;
    _asIs = true;
    try {
      write();
    } finally {
      _asIs = before;
    }
  }

  void asPasted(VoidCallback write) {
    _pasting = true;
    try {
      write();
    } finally {
      _pasting = false;
    }
  }

  List<PromptChip> chipsOf(int line) => promptChips(
    _lines.shown(line),
    last: line == _lines.count - 1,
    isSkill: isSkill,
  );

  Whole _wholeIn(int line, int from) => [
    for (final chip in chipsOf(line))
      if (chip.start >= from) (start: chip.start - from, end: chip.end - from),
  ];

  int? codeLines(int line) => switch (kinds.blockAt(line)) {
    null => null,
    (:final first, :final last, :final closed) =>
      last - first - (closed ? 1 : 0),
  };

  void _redrawn() => notifyListeners();

  bool _blank(int line) =>
      kinds[line].kind == LineKind.prose && _lines.shown(line).isEmpty;

  @override
  TextEditingValue formatEditUpdate(
    TextEditingValue old,
    TextEditingValue next,
  ) {
    if (old.text != next.text) _converted = null;
    if (_asIs || old.text != _lines.text) return next;
    final carried = _carried;
    final apart = _apart;
    _carried = null;
    _apart = null;
    if (old.text == next.text) {
      final committed = old.composing.isValid && !next.composing.isValid;
      return committed ? _committed(next, apart) : next;
    }
    final range = insertedRange(old, next);
    final typed = range.textInside(next.text);
    final replaced = TextRange(
      start: range.start,
      end: range.start + old.text.length - next.text.length + typed.length,
    );
    final line = _lines.lineAt(replaced.start);
    if (next.composing.isValid && !next.composing.isCollapsed) {
      _apart = apart ?? (_standsApart(line) ? line : null);
      if (!kinds.codeHolds(_lines, replaced.start) &&
          kinds[line].kind == LineKind.prose) {
        _holds = {line: kinds.holdOf(line) ?? LineHold.waiting};
      }
      return kinds.fenced(_lines, replaced, next);
    }
    if (typed.isEmpty) {
      return _emptied(old, replaced, next) ??
          kinds.fenced(_lines, replaced, next);
    }
    if (_pasting) return kinds.fenced(_lines, replaced, next);
    if (typed == '\n') {
      final entered =
          _entered(old, replaced) ?? kinds.fenced(_lines, replaced, next);
      if (carried != null &&
          carried.caret == range.start &&
          carried.text == old.text) {
        _carried = (
          text: entered.text,
          caret: entered.selection.extentOffset,
          marks: carried.marks,
        );
      }
      return entered;
    } else if (typed.characters.length == 1) {
      final written = _written(old, next, replaced, typed, carried);
      if (written != null) return written;
    }
    return kinds.fenced(_lines, replaced, next);
  }
}

TextEditingValue _applied(String text, LineEdit edit) => TextEditingValue(
  text: text.replaceRange(edit.start, edit.end, edit.text),
  selection: TextSelection.collapsed(offset: edit.caret),
);
