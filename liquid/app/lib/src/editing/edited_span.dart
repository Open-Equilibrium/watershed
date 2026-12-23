import 'dart:math';

import 'package:flutter/services.dart';

({int from, int oldEnd}) editedSpan(
  TextEditingValue before,
  TextEditingValue next,
) => _editedAt(before, next) ?? _diffed(before.text, next.text);

TextRange insertedRange(TextEditingValue before, TextEditingValue next) {
  final edit = editedSpan(before, next);
  final end = next.text.length - (before.text.length - edit.oldEnd);
  return TextRange(start: edit.from, end: max(edit.from, end));
}

({int from, int oldEnd})? _editedAt(
  TextEditingValue before,
  TextEditingValue next,
) {
  final selection = before.selection;
  final caret = next.selection.baseOffset;
  if (!selection.isValid || caret < 0) return null;
  final old = before.text;
  final text = next.text;
  final replaced = (from: selection.start, oldEnd: selection.end);
  final from = min(selection.start, caret);
  final removed = (from: from, oldEnd: from + old.length - text.length);
  for (final edit in [replaced, removed]) {
    if (edit.oldEnd < edit.from || edit.oldEnd > old.length) continue;
    final newEnd = text.length - (old.length - edit.oldEnd);
    if (newEnd >= edit.from &&
        text.startsWith(old.substring(0, edit.from)) &&
        text.endsWith(old.substring(edit.oldEnd))) {
      return edit;
    }
  }
  return null;
}

({int from, int oldEnd}) _diffed(String old, String text) {
  var from = 0;
  final shared = min(old.length, text.length);
  while (from < shared && old.codeUnitAt(from) == text.codeUnitAt(from)) {
    from++;
  }
  var oldEnd = old.length;
  var newEnd = text.length;
  while (oldEnd > from &&
      newEnd > from &&
      old.codeUnitAt(oldEnd - 1) == text.codeUnitAt(newEnd - 1)) {
    oldEnd--;
    newEnd--;
  }
  return (from: from, oldEnd: oldEnd);
}
