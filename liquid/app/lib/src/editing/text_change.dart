import 'dart:math';

import 'package:flutter/widgets.dart';

import 'lines.dart';

TextChange changeBetween(String before, String now, [int caret = -1]) {
  final shorter = min(before.length, now.length);
  var start = 0;
  var end = 0;
  void grow(int most) {
    while (end < most &&
        before.codeUnitAt(before.length - 1 - end) ==
            now.codeUnitAt(now.length - 1 - end)) {
      end++;
    }
  }

  bool splits(String text, int at) =>
      at < text.length && (text.codeUnitAt(at) & 0xFC00) == 0xDC00;

  if (caret >= 0) grow(min(shorter, now.length - caret));
  while (start < shorter - end &&
      before.codeUnitAt(start) == now.codeUnitAt(start)) {
    start++;
  }
  grow(shorter - start);
  if (start > 0 && (splits(before, start) || splits(now, start))) start--;
  if (end > 0 && splits(before, before.length - end)) end--;
  return (
    start: start,
    removed: before.substring(start, before.length - end),
    inserted: now.substring(start, now.length - end),
  );
}

TextChange _whole(String from, String to) {
  final (:start, :removed, :inserted) = changeBetween(from, to);
  final left = CharacterRange.at(from, start, start + removed.length);
  final came = CharacterRange.at(to, start, start + inserted.length);
  final before = min(left.stringBeforeLength, came.stringBeforeLength);
  final after = min(left.stringAfterLength, came.stringAfterLength);
  return (
    start: before,
    removed: from.substring(before, from.length - after),
    inserted: to.substring(before, to.length - after),
  );
}

TextEditingValue joined(String from, TextEditingValue mine, String theirs) {
  if (mine.text == theirs) return mine;
  final (:start, :removed, inserted: insert) = _whole(from, mine.text);
  final (start: other, removed: gone, inserted: added) = _whole(from, theirs);
  int moved(int at) => at <= other
      ? at
      : at < other + gone.length
      ? other + added.length
      : at + added.length - gone.length;

  final at = moved(start);
  final end = start + removed.length;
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
      : moved(offset - insert.length + removed.length) + grown;
  int whole(int offset) => offset <= 0
      ? offset
      : text.length - CharacterRange.at(text, offset).stringAfterLength;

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
      baseOffset: whole(placed(mine.selection.baseOffset)),
      extentOffset: whole(placed(mine.selection.extentOffset)),
    ),
    composing: TextRange(start: whole(first), end: whole(last)),
  );
}
