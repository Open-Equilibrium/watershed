import 'package:flutter/services.dart';

import '../../editing/lines.dart';
import 'list_lines.dart';
import '../../editing/markdown_lines.dart';

extension CodeFences on MarkdownLines {
  ({int first, int last, bool closed})? blockAt(int line) {
    final block = codeAt(line);
    if (block == null) return null;
    final (:first, :last) = block;
    final closed = this[last].kind == .closing;
    final code = last - first - (closed ? 1 : 0);
    return code == 0 ? null : (first: first, last: last, closed: closed);
  }

  ({int first, int last, bool closed})? _around(Lines lines, int offset) {
    final block = blockAt(lines.lineAt(offset));
    if (block == null) return null;
    final (:first, :last, :closed) = block;
    return offset < lines.startOf(first + 1) ||
            offset > lines.endOf(closed ? last - 1 : last)
        ? null
        : block;
  }

  bool codeHolds(Lines lines, int offset) => _around(lines, offset) != null;

  String fenceAt(int first) {
    final fence = this[first].fence!;
    final widened = this.widened;
    return widened != null && widened.line == first && widened.wide == fence
        ? widened.fence
        : fence;
  }

  TextEditingValue narrowed(Lines lines, int first, TextEditingValue next) {
    final start = lines.startOf(first);
    final fence = fenceAt(first);
    widened = null;
    return _spliced(next, start, start + this[first].fence!.length, fence);
  }

  TextEditingValue fenced(
    Lines lines,
    TextRange replaced,
    TextEditingValue next,
  ) {
    final above = _around(lines, replaced.start);
    final below = replaced.isCollapsed ? above : _around(lines, replaced.end);
    if (above == null && below == null) return next;
    final moved = next.text.length - lines.text.length;
    final opened = below == null || above?.first == below.first
        ? null
        : _reopened(lines, below, replaced.end);
    if (opened != null) {
      final end = replaced.end + moved;
      final closing = above == null ? '' : '\n${this[above.first].fence!}';
      return _spliced(next, end, end, '$closing\n$opened');
    }
    if (above != null && below != null && above.first == below.first) {
      return _fitted(lines, above, next, moved);
    }
    if (above == null) {
      if (!below!.closed) return next;
      return _spliced(
        next,
        lines.endOf(below.last - 1) + moved,
        lines.endOf(below.last) + moved,
        '',
      );
    }
    final fence = this[above.first].fence!;
    if (below == null) {
      final from = replaced.end + moved;
      final found = next.text.indexOf('\n', from);
      final end = found < 0 ? next.text.length : found;
      return _spliced(next, end, end, '\n$fence');
    }
    if (!below.closed) return next;
    return _spliced(
      next,
      lines.startOf(below.last) + moved,
      lines.endOf(below.last) + moved,
      fence,
    );
  }

  String? _reopened(
    Lines lines,
    ({int first, int last, bool closed}) block,
    int end,
  ) {
    final line = lines.lineAt(end);
    final code = block.closed ? block.last - 1 : block.last;
    return line < code && end == lines.endOf(line)
        ? lines.raw(block.first)
        : null;
  }

  TextEditingValue _fitted(
    Lines lines,
    ({int first, int last, bool closed}) block,
    TextEditingValue next,
    int moved,
  ) {
    final fence = this[block.first].fence!;
    final from = lines.startOf(block.first + 1);
    final to = lines.endOf(block.closed ? block.last - 1 : block.last) + moved;
    final narrow = fenceAt(block.first);
    final needed = fenceFor(next.text.substring(from, to), narrow);
    widened = needed == narrow
        ? null
        : (line: block.first, wide: needed, fence: narrow);
    if (needed == fence) return next;
    final closed = block.closed
        ? _spliced(next, to + 1, lines.endOf(block.last) + moved, needed)
        : next;
    final start = lines.startOf(block.first);
    return _spliced(closed, start, start + fence.length, needed);
  }
}

String fenceFor(String code, String fence) {
  var length = fence.length;
  for (final line in code.split('\n')) {
    if (!MarkdownLine.closes(line, fence)) continue;
    final run = line.trimRight().length;
    if (run >= length) length = run + 1;
  }
  return fence[0] * length;
}

final _exits = RegExp(r'^(?:`{3,}|~{3,})[ \t]*$');
final _blanks = RegExp(r'^[ \t]*');

LineEdit enterInCode(
  String code, {
  required int start,
  required int caret,
  required int blockEnd,
  required bool closed,
  required String fence,
}) {
  final at = caret - start;
  final lineStart = at == 0 ? 0 : code.lastIndexOf('\n', at - 1) + 1;
  final found = code.indexOf('\n', at);
  final lineEnd = found < 0 ? code.length : found;
  final line = code.substring(lineStart, lineEnd);
  final last = lineEnd == code.length;
  final fenced = last && at == lineEnd && _exits.hasMatch(line);
  final blank = last && at == lineEnd && code.endsWith('\n\n');
  if (!fenced && !blank) {
    final indent = _blanks.stringMatch(code.substring(lineStart, at))!;
    return (
      start: caret,
      end: caret,
      text: '\n$indent',
      caret: caret + 1 + indent.length,
    );
  }
  final kept = fenced
      ? lineStart == 0
            ? 0
            : lineStart - 1
      : code.length - 2;
  final close = closed ? '' : '\n$fence';
  return (
    start: start + kept,
    end: blockEnd,
    text: '$close${closed ? '\n$fence' : ''}\n',
    caret: start + kept + 1 + fence.length + 1,
  );
}

TextEditingValue _spliced(
  TextEditingValue value,
  int start,
  int end,
  String text,
) {
  final by = text.length - (end - start);
  int moved(int offset) => offset <= start
      ? offset
      : offset >= end
      ? offset + by
      : start + text.length;
  final selection = value.selection;
  return TextEditingValue(
    text: value.text.replaceRange(start, end, text),
    selection: selection.copyWith(
      baseOffset: moved(selection.baseOffset),
      extentOffset: moved(selection.extentOffset),
    ),
    composing: value.composing.isValid
        ? TextRange(
            start: moved(value.composing.start),
            end: moved(value.composing.end),
          )
        : value.composing,
  );
}
