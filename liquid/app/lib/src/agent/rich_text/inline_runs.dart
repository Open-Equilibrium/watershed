import 'dart:math';

import 'inline_markdown.dart';

typedef InlineRun = ({String text, Set<InlineMark> marks});

const _outside = [
  InlineMark.bold,
  InlineMark.strike,
  InlineMark.italic,
  InlineMark.code,
];

List<InlineRun> inlineRuns(String text) => [
  for (final (:start, :end, :marks) in inlineMarkdown(text))
    (text: text.substring(start, end), marks: marks),
];

typedef Whole = Iterable<({int start, int end})>;

InlinePiece? pieceAt(String text, int column, [Whole whole = const []]) {
  InlinePiece? found;
  for (final piece in inlineMarkdown(text, whole)) {
    if (column < piece.start || column > piece.end) continue;
    if (found == null || column > piece.start && column < piece.end) {
      found = piece;
    } else if (found.marks.length < piece.marks.length) {
      found = piece;
    }
  }
  return found;
}

(List<InlineRun>, List<InlineRun>) splitRuns(
  String text,
  int column, [
  Whole whole = const [],
]) {
  final before = <InlineRun>[];
  final after = <InlineRun>[];
  for (final (:start, :end, :marks) in inlineMarkdown(text, whole)) {
    final cut = min(max(column, start), end);
    if (cut > start) {
      before.add((text: text.substring(start, cut), marks: marks));
    }
    if (end > cut) after.add((text: text.substring(cut, end), marks: marks));
  }
  return (before, after);
}

class InlineSource {
  InlineSource._(this.text, this.starts, this.ends);

  factory InlineSource.of(List<InlineRun> runs) {
    final parts = _parts(runs);
    final out = StringBuffer();
    final starts = List<int?>.filled(runs.length, null);
    final ends = List.filled(runs.length, 0);
    final open = <InlineMark>[];
    void close(bool Function(InlineMark mark) kept) {
      final stays = open.takeWhile(kept).length;
      while (open.length > stays) {
        out.write(inlineDelimiters[open.removeLast()]);
      }
    }

    for (final (index, (:run, :text, :marks)) in parts.indexed) {
      close(marks.contains);
      final opening = [
        for (final mark in _outside)
          if (marks.contains(mark) && !open.contains(mark)) mark,
      ]..sort((a, b) => _length(parts, index, b) - _length(parts, index, a));
      for (final mark in opening.where((mark) => mark != InlineMark.code)) {
        open.add(mark);
        out.write(inlineDelimiters[mark]);
      }
      if (opening.contains(InlineMark.code)) {
        open.add(InlineMark.code);
        out.write(inlineDelimiters[InlineMark.code]);
      }
      starts[run] ??= out.length;
      out.write(text);
      ends[run] = out.length;
    }
    close((_) => false);
    for (var run = 1; run < ends.length; run++) {
      ends[run] = max(ends[run], ends[run - 1]);
    }
    return InlineSource._(out.toString(), [
      for (final (run, start) in starts.indexed) start ?? ends[run],
    ], ends);
  }

  final String text;
  final List<int> starts;
  final List<int> ends;

  bool holds(List<InlineRun> runs) {
    String shown(Iterable<InlineRun> runs) =>
        [for (final (:text, marks: _) in runs) text].join();
    return shown(inlineRuns(text)) == shown(runs);
  }

  static int _length(List<_Part> parts, int from, InlineMark mark) => parts
      .skip(from)
      .takeWhile((part) => part.marks.contains(mark))
      .fold(0, (length, part) => length + part.text.length);

  static List<_Part> _parts(List<InlineRun> runs) {
    final parts = <_Part>[];
    for (final (index, (:text, :marks)) in runs.indexed) {
      if (text.isEmpty) continue;
      if (marks.isEmpty || marks.contains(InlineMark.code)) {
        parts.add((run: index, text: text, marks: marks));
        continue;
      }
      final body = text.trimLeft();
      final lead = text.length - body.length;
      final core = body.trimRight();
      for (final (piece, own) in [
        (text.substring(0, lead), null),
        (core, marks),
        (body.substring(core.length), null),
      ]) {
        if (piece.isEmpty) continue;
        parts.add((run: index, text: piece, marks: own ?? const {}));
      }
    }
    for (var at = 1; at + 1 < parts.length; at++) {
      final part = parts[at];
      if (part.text.trim().isNotEmpty) continue;
      var next = at + 1;
      while (next + 1 < parts.length && parts[next].text.trim().isEmpty) {
        next++;
      }
      parts[at] = (
        run: part.run,
        text: part.text,
        marks: parts[at - 1].marks.intersection(parts[next].marks)
          ..remove(InlineMark.code),
      );
    }
    return parts;
  }
}

typedef _Part = ({int run, String text, Set<InlineMark> marks});
