import 'dart:math';

import 'package:flutter/services.dart';

typedef LineEdit = ({int start, int end, String text, int caret});

enum ListKind { ordered, task, bullet }

class ListMarker {
  const ListMarker({
    required this.kind,
    required this.indent,
    required this.space,
    required this.end,
    required this.column,
    this.bullet = '',
    this.number = '',
    this.delimiter = '',
    this.task = false,
  });

  final ListKind kind;
  final String indent;
  final String space;
  final int end;
  final int column;
  final String bullet;
  final String number;
  final String delimiter;
  final bool task;

  int get width => indentWidth(indent);

  static final _indent = RegExp(r'^[ \t]*');
  static final _ordered = RegExp(r'^(\d{1,9})([.)])((?:[ \t]+)|\s*$)');
  static final _checkbox = RegExp(r'^\[[ xX]\]((?:[ \t]+)|\s*$)');
  static final _task = RegExp(
    r'^([-*+])([ \t]{1,4})\[[ xX]\]((?:[ \t]+)|\s*$)',
  );
  static final _bullet = RegExp(r'^([-*+])((?:[ \t]+)|\s*$)');

  static ListMarker? of(String line) {
    final indent = _indent.stringMatch(line)!;
    final rest = line.substring(indent.length);
    if (_ordered.firstMatch(rest) case final match?) {
      final space = match[3]!;
      final checkbox = space.isEmpty
          ? null
          : _checkbox.firstMatch(rest.substring(match.end));
      return ListMarker(
        kind: ListKind.ordered,
        indent: indent,
        number: match[1]!,
        delimiter: match[2]!,
        space: checkbox == null ? space : checkbox[1]!,
        task: checkbox != null,
        end: indent.length + match.end + (checkbox?.end ?? 0),
        column: contentColumn(indent, match[1]!.length + 1, space),
      );
    }
    final task = _task.firstMatch(rest);
    if (task != null && indentWidth(task[2]!, indentWidth(indent) + 1) <= 4) {
      return ListMarker(
        kind: ListKind.task,
        indent: indent,
        bullet: task[1]!,
        space: task[3]!,
        end: indent.length + task.end,
        column: contentColumn(indent, 1, task[2]!),
      );
    }
    if (_bullet.firstMatch(rest) case final match?) {
      return ListMarker(
        kind: ListKind.bullet,
        indent: indent,
        bullet: match[1]!,
        space: match[2]!,
        end: indent.length + match.end,
        column: contentColumn(indent, 1, match[2]!),
      );
    }
    return null;
  }

  String get next => switch (kind) {
    ListKind.ordered =>
      '$indent${nextNumber(number)}$delimiter ${task ? '[ ] ' : ''}',
    ListKind.task => '$indent$bullet [ ] ',
    ListKind.bullet => '$indent$bullet ',
  };
}

const _mostNumber = 999999999;

int contentColumn(String indent, int markerWidth, String padding) {
  final end = indentWidth(indent) + markerWidth;
  final space = indentWidth(padding, end);
  return end + (space >= 1 && space <= 4 ? space : 1);
}

String nextNumber(String number) {
  final next = '${int.parse(number) + 1}'.padLeft(number.length, '0');
  return next.length <= 9 ? next : number;
}

int indentWidth(String line, [int from = 0]) {
  var column = from;
  for (var at = 0; at < line.length; at++) {
    if (line[at] == ' ') {
      column++;
    } else if (line[at] == '\t') {
      column += 4 - column % 4;
    } else {
      break;
    }
  }
  return column - from;
}

String _indentOf(String line) => ListMarker._indent.stringMatch(line)!;

({int start, int end, String text}) _lineAt(String text, int at) {
  final start = at == 0 ? 0 : text.lastIndexOf('\n', at - 1) + 1;
  final found = text.indexOf('\n', at);
  final end = found < 0 ? text.length : found;
  return (start: start, end: end, text: text.substring(start, end));
}

bool _inside(List<TextRange> chips, int at) =>
    chips.any((chip) => at > chip.start && at < chip.end);

Iterable<ListMarker> _above(
  String text,
  int start,
  List<TextRange> chips,
) sync* {
  while (start > 0) {
    final end = start - 1;
    start = end == 0 ? 0 : text.lastIndexOf('\n', end - 1) + 1;
    for (final chip in chips.reversed) {
      if (chip.start < start && chip.end > start) {
        start = chip.start == 0
            ? 0
            : text.lastIndexOf('\n', chip.start - 1) + 1;
      }
    }
    final marker = ListMarker.of(text.substring(start, end));
    if (marker == null) return;
    yield marker;
  }
}

ListMarker? _parent(
  String text,
  int start,
  ListMarker marker,
  List<TextRange> chips,
) => _above(
  text,
  start,
  chips,
).where((above) => above.width < marker.width).firstOrNull;

typedef _Shift = ({int column, int shift});

({int end, String text})? _renumbered(
  String text,
  int lineEnd,
  ListMarker marker,
  List<TextRange> chips, [
  int? from,
  List<_Shift> shifts = const [],
]) {
  final base = marker.width;
  final parts = <String>[];
  final parents = [...shifts];
  var expected = from ?? int.parse(marker.number) + 2;
  var position = lineEnd;
  var copied = lineEnd;
  while (position < text.length && expected <= _mostNumber) {
    final start = position + 1;
    final found = text.indexOf('\n', start);
    final end = found < 0 ? text.length : found;
    position = end;
    if (_inside(chips, start)) continue;
    final line = text.substring(start, end);
    final width = indentWidth(line);
    if (line.trim().isEmpty || width < base) break;
    while (parents.isNotEmpty && parents.last.column > width) {
      parents.removeLast();
    }
    if (width > base) {
      final shift = parents.lastOrNull?.shift ?? 0;
      if (shift == 0) continue;
      final indent = _indentOf(line);
      final moved = ' ' * (width + shift);
      parts
        ..add(text.substring(copied, start))
        ..add(moved);
      copied = start + indent.length;
      if (ListMarker.of(line) case final child?) {
        final after = ListMarker.of(moved + line.substring(indent.length))!;
        parents.add((column: child.column, shift: after.column - child.column));
      }
      continue;
    }
    final current = ListMarker.of(line);
    if (current == null ||
        current.kind != ListKind.ordered ||
        current.delimiter != marker.delimiter) {
      break;
    }
    final numberStart = start + current.indent.length;
    final numberEnd = numberStart + current.number.length;
    final next = current.number.startsWith('0')
        ? '$expected'.padLeft(current.number.length, '0')
        : '$expected';
    if (next != current.number) {
      parts
        ..add(text.substring(copied, numberStart))
        ..add(next);
      copied = numberEnd;
      if (next.length != current.number.length) {
        final after = ListMarker.of(
          current.indent + next + text.substring(numberEnd, end),
        )!;
        parents.add((
          column: current.column,
          shift: after.column - current.column,
        ));
      }
    }
    expected++;
  }
  return parts.isEmpty ? null : (end: copied, text: parts.join());
}

LineEdit? continueList(
  String text,
  int caret, {
  List<TextRange> chips = const [],
  bool nested = false,
}) {
  final line = _lineAt(text, caret);
  final marker = ListMarker.of(line.text);
  if (marker == null || marker.space.isEmpty) return null;
  final markerEnd = line.start + marker.end;
  if (caret < markerEnd || _inside(chips, caret)) return null;
  if (text.substring(markerEnd, line.end).trim().isEmpty) {
    final parent = _parent(text, line.start, marker, chips);
    final lifted = parent?.next ?? '';
    final after = line.start + lifted.length;
    final end = max(caret, markerEnd);
    final following = parent?.kind == ListKind.ordered
        ? _renumbered(text, line.end, parent!, chips)
        : null;
    return following == null
        ? (start: line.start, end: end, text: lifted, caret: after)
        : (
            start: line.start,
            end: following.end,
            text: lifted + text.substring(end, line.end) + following.text,
            caret: after,
          );
  }
  final inserted = '\n${marker.next}';
  final after = caret + inserted.length;
  final following = marker.kind == ListKind.ordered
      ? _renumbered(text, line.end, marker, chips, null, [
          if (nested)
            (
              column: marker.column,
              shift: ListMarker.of(marker.next)!.column - marker.column,
            ),
        ])
      : null;
  return following == null
      ? (start: caret, end: caret, text: inserted, caret: after)
      : (
          start: caret,
          end: following.end,
          text: inserted + text.substring(caret, line.end) + following.text,
          caret: after,
        );
}

LineEdit? renumberList(String text, int caret) {
  final line = _lineAt(text, caret);
  final marker = ListMarker.of(line.text);
  if (marker == null || marker.kind != ListKind.ordered) return null;
  final first = int.parse(marker.number) + 1;
  final following = _renumbered(text, line.end, marker, const [], first);
  return following == null
      ? null
      : (
          start: line.end,
          end: following.end,
          text: following.text,
          caret: line.end,
        );
}

bool nests(String text, int at) {
  final line = _lineAt(text, at);
  final marker = ListMarker.of(line.text);
  if (marker == null) return false;
  return _above(text, line.start, const [])
      .takeWhile((above) => above.width >= marker.width)
      .any((above) => above.width == marker.width);
}

LineEdit? liftItem(String text, int caret) {
  final line = _lineAt(text, caret);
  final marker = ListMarker.of(line.text);
  if (marker == null || marker.indent.isEmpty) return null;
  final parent = _parent(text, line.start, marker, const []);
  if (parent == null ||
      parent.kind == marker.kind ||
      parent.task ||
      [parent.kind, marker.kind].contains(ListKind.task)) {
    return outdentList(text, caret, caret);
  }
  final column = ListMarker.of(parent.next)!.column;
  final following = _renumbered(
    text,
    line.end,
    parent,
    const [],
    parent.kind == ListKind.ordered ? null : 0,
    [
      (column: marker.width, shift: column - marker.width),
      (column: marker.column, shift: column - marker.column),
    ],
  );
  final end = line.start + marker.end;
  return (
    start: line.start,
    end: following?.end ?? end,
    text:
        parent.next +
        (following == null
            ? ''
            : text.substring(end, line.end) + following.text),
    caret: line.start + parent.next.length + max(0, caret - end),
  );
}

LineEdit? indentList(
  String text,
  int start,
  int end, [
  List<TextRange> chips = const [],
]) => start == end
    ? _indentLine(text, start, chips)
    : _editLines(text, start, end, chips, deeper: true);

LineEdit? outdentList(
  String text,
  int start,
  int end, [
  List<TextRange> chips = const [],
]) => start == end
    ? _outdentLine(text, start, chips)
    : _editLines(text, start, end, chips, deeper: false);

({int replaced, String text}) _nested(ListMarker marker, ListMarker? before) {
  if (marker.kind != ListKind.ordered) return (replaced: 0, text: '');
  final continues =
      before?.kind == ListKind.ordered && before!.delimiter == marker.delimiter;
  return (
    replaced: marker.number.length,
    text: continues ? nextNumber(before.number) : '1',
  );
}

LineEdit _moved(
  String text,
  ({int start, int end, String text}) line,
  int caret,
  ListMarker marker,
  String indent,
  ({int replaced, String text}) number,
  ({int end, String text})? following,
) {
  final replacedEnd = line.start + marker.indent.length + number.replaced;
  final replacement = indent + number.text;
  final after = caret < replacedEnd
      ? line.start + indent.length
      : caret - replacedEnd + line.start + replacement.length;
  return following == null
      ? (start: line.start, end: replacedEnd, text: replacement, caret: after)
      : (
          start: line.start,
          end: following.end,
          text:
              replacement +
              text.substring(replacedEnd, line.end) +
              following.text,
          caret: after,
        );
}

LineEdit? _indentLine(String text, int caret, List<TextRange> chips) {
  final line = _lineAt(text, caret);
  final marker = ListMarker.of(line.text);
  if (marker == null || _inside(chips, caret)) return null;
  ListMarker? child;
  for (final above in _above(text, line.start, chips)) {
    if (above.width < marker.width) break;
    if (above.width > marker.width) {
      if (child == null || above.width < child.width) child = above;
      continue;
    }
    return _moved(
      text,
      line,
      caret,
      marker,
      child?.indent ?? above.indent + ' ' * (above.column - above.width),
      _nested(marker, child),
      marker.kind == ListKind.ordered
          ? _renumbered(text, line.end, marker, chips, int.parse(marker.number))
          : null,
    );
  }
  return (start: line.start, end: line.start, text: '  ', caret: caret + 2);
}

final _oneStep = RegExp(r'^(?:\t| {1,2})');

LineEdit? _outdentLine(String text, int caret, List<TextRange> chips) {
  final line = _lineAt(text, caret);
  final marker = ListMarker.of(line.text);
  if (marker == null || marker.indent.isEmpty || _inside(chips, caret)) {
    return null;
  }
  final parent = _parent(text, line.start, marker, chips);
  final continues =
      parent?.kind == ListKind.ordered &&
      marker.kind == ListKind.ordered &&
      parent!.delimiter == marker.delimiter;
  final following = continues
      ? _renumbered(text, line.end, parent, chips)
      : null;
  final left = continues ? _renumbered(text, line.end, marker, chips, 1) : null;
  return _moved(
    text,
    line,
    caret,
    marker,
    parent?.indent ?? marker.indent.replaceFirst(_oneStep, ''),
    continues ? _nested(marker, parent) : (replaced: 0, text: ''),
    left != null && following != null
        ? (
            end: following.end,
            text: left.text + following.text.substring(left.end - line.end),
          )
        : left ?? following,
  );
}

int _lineStart(String text, int line) {
  var start = 0;
  for (var at = 0; at < line; at++) {
    start = text.indexOf('\n', start) + 1;
  }
  return start;
}

LineEdit? _editLines(
  String text,
  int start,
  int end,
  List<TextRange> chips, {
  required bool deeper,
}) {
  final roots = <({int index, int width})>[];
  final children = <({int index, int width, int parent, int root})>[];
  final open = <({int index, int width, int root})>[];
  var flat = true;
  var endLine = 0;
  var endFromLineEnd = 0;
  var endsAtLineStart = false;
  for (var lineStart = 0, index = 0; lineStart <= text.length; index++) {
    final found = text.indexOf('\n', lineStart);
    final lineEnd = found < 0 ? text.length : found;
    if (lineStart <= end && end <= lineEnd) {
      endLine = index;
      endFromLineEnd = lineEnd - end;
      endsAtLineStart = end == lineStart;
    }
    if (lineEnd >= start && lineStart < end) {
      final marker = ListMarker.of(text.substring(lineStart, lineEnd));
      if (marker != null &&
          (marker.indent.isNotEmpty || marker.kind == ListKind.ordered)) {
        flat = false;
      }
      if (marker == null || _inside(chips, lineStart)) {
        open.clear();
      } else {
        final width = marker.width;
        while (open.isNotEmpty && open.last.width >= width) {
          open.removeLast();
        }
        final parent = open.lastOrNull;
        if (parent != null) {
          children.add((
            index: index,
            width: width,
            parent: parent.index,
            root: parent.root,
          ));
        } else {
          roots.add((index: index, width: width));
        }
        open.add((index: index, width: width, root: parent?.root ?? index));
      }
    }
    if (found < 0 || lineStart > end) break;
    lineStart = found + 1;
  }
  var next = text;
  final shifts = <int, int>{};
  int column(String text, int line) =>
      ListMarker.of(_lineAt(text, _lineStart(text, line)).text)?.column ?? 0;
  int shift(int line) => column(next, line) - column(text, line);
  void edit(int line) {
    final at = _lineStart(next, line);
    final edit = deeper
        ? _indentLine(next, at, chips)
        : _outdentLine(next, at, chips);
    if (edit == null) return;
    next = next.replaceRange(edit.start, edit.end, edit.text);
    shifts[line] = shift(line);
  }

  void moveChild(({int index, int width, int parent, int root}) child) {
    final by = shifts[child.parent];
    if (by == null) return edit(child.index);
    if (by == 0) {
      shifts[child.index] = 0;
      return;
    }
    final at = _lineStart(next, child.index);
    final indent = _indentOf(_lineAt(next, at).text);
    next = next.replaceRange(
      at,
      at + indent.length,
      ' ' * max(0, child.width + by),
    );
    shifts[child.index] = shift(child.index);
  }

  bool wentDeeper(int root) => (shifts[root] ?? 0) > 0;
  if (deeper && chips.isEmpty && flat && roots.isNotEmpty) {
    edit(roots.first.index);
    final lines = next.split('\n');
    var indent = _indentOf(lines[roots.first.index]);
    for (var root = 1; root < roots.length; root++) {
      final index = roots[root].index;
      if (index != roots[root - 1].index + 1) indent = '  ';
      lines[index] = indent + lines[index];
    }
    next = lines.join('\n');
  } else {
    roots.sort(
      (a, b) => a.width != b.width ? a.width - b.width : a.index - b.index,
    );
    for (final root in roots) {
      edit(root.index);
      if (!wentDeeper(root.index)) continue;
      children.where((child) => child.root == root.index).forEach(moveChild);
    }
    children.where((child) => !wentDeeper(child.root)).forEach(moveChild);
  }
  if (next == text) return null;
  var before = 0;
  while (before < text.length &&
      before < next.length &&
      text[before] == next[before]) {
    before++;
  }
  var after = 0;
  while (after < text.length - before &&
      after < next.length - before &&
      text[text.length - 1 - after] == next[next.length - 1 - after]) {
    after++;
  }
  final last = _lineAt(next, _lineStart(next, endLine));
  return (
    start: before,
    end: text.length - after,
    text: next.substring(before, next.length - after),
    caret: endsAtLineStart
        ? last.start
        : max(last.start, last.end - endFromLineEnd),
  );
}
