import 'package:flutter/services.dart';

import '../rust/api/workspace.dart';
import 'workspace_state.dart';

(int, int, String) difference(String from, String to) {
  final shorter = to.length < from.length ? to.length : from.length;
  var start = 0;
  while (start < shorter && to.codeUnitAt(start) == from.codeUnitAt(start)) {
    start++;
  }
  var end = 0;
  while (end < shorter - start &&
      to.codeUnitAt(to.length - 1 - end) ==
          from.codeUnitAt(from.length - 1 - end)) {
    end++;
  }
  bool trail(int at) =>
      at < from.length && (from.codeUnitAt(at) & 0xFC00) == 0xDC00;
  if (start > 0 && trail(start)) start--;
  if (end > 0 && trail(from.length - end)) end--;
  return (
    start,
    from.length - start - end,
    to.substring(start, to.length - end),
  );
}

int rebased(int at, String from, String to) {
  final (start, delete, insert) = difference(from, to);
  if (at <= start) return at;
  if (at >= start + delete) return at + insert.length - delete;
  return start;
}

TextEditingValue joined(String from, TextEditingValue mine, String theirs) {
  if (mine.text == theirs) return mine;
  final (start, delete, insert) = difference(from, mine.text);
  final (other, gone, added) = difference(from, theirs);
  int moved(int at) => at <= other
      ? at
      : at < other + gone
      ? other + added.length
      : at + added.length - gone;

  final at = moved(start);
  final end = start + delete;
  final inside = start <= other && other < end;
  final text = theirs.replaceRange(
    at,
    moved(end),
    inside ? '$insert$added' : insert,
  );
  final grown = text.length - theirs.length;
  int placed(int offset) => offset <= start
      ? moved(offset)
      : offset <= start + insert.length
      ? at + offset - start
      : moved(offset - insert.length + delete) + grown;

  final addedAt = other < start
      ? other
      : inside
      ? at + insert.length
      : other + grown;
  final addedEnd = addedAt + added.length;
  var first = placed(mine.composing.start);
  var last = placed(mine.composing.end);
  if (first <= addedAt && addedEnd <= last) {
    other < start ? first = addedEnd : last = addedAt;
  }
  return TextEditingValue(
    text: text,
    selection: TextSelection(
      baseOffset: placed(mine.selection.baseOffset),
      extentOffset: placed(mine.selection.extentOffset),
    ),
    composing: TextRange(start: first, end: last),
  );
}

BridgeMutation textEdit(String page, String block, String from, String to) {
  final (at, delete, insert) = difference(from, to);
  return mutation(
    BridgeMutationKind.editText,
    page: page,
    block: block,
    at: at,
    delete: delete,
    text: insert,
  );
}
