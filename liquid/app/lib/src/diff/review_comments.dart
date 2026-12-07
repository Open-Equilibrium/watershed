import 'dart:math' as math;

import '../rust/api/session.dart';
import 'diff_model.dart';

/// A comment being written on lines of one file: from [anchor], where it started, to [end], both
/// indexes into the file's lines. Shift-clicking another line moves [end] and keeps [anchor].
typedef ReviewDraft = ({String path, int anchor, int end});

({int start, int end}) draftRange(ReviewDraft draft) => (
  start: math.min(draft.anchor, draft.end),
  end: math.max(draft.anchor, draft.end),
);

/// A diff comment on the lines from [start] to [end] of one file's [lines], as T3 Code's diff
/// comment is built: the record T3 keeps with the next message (ADR-0350).
BridgeReviewComment reviewCommentOf({
  required String sectionId,
  required String sectionTitle,
  required String filePath,
  required List<DiffLine> lines,
  required int start,
  required int end,
  required String text,
}) {
  final selected = lines.sublist(start, end + 1);
  final first = selected.first.newNumber ?? selected.first.oldNumber;
  final last = selected.last.newNumber ?? selected.last.oldNumber;
  final marker = _markerOf(selected);
  final range = first == null || last == null
      ? (selected.length == 1 ? 'line' : '${selected.length} lines')
      : first == last
      ? '$marker$first'
      : '$marker$first to $marker$last';
  return BridgeReviewComment(
    sectionId: sectionId,
    sectionTitle: sectionTitle,
    filePath: filePath,
    startIndex: start,
    endIndex: end,
    rangeLabel: range,
    text: text.trim(),
    diff: selected
        .map((line) => '${_signOf(line.kind)}${line.text}')
        .join('\n'),
    fenceLanguage: 'diff',
  );
}

/// The composer chip's label: the file's name and the commented range.
String reviewCommentLabel(BridgeReviewComment comment) {
  final path = comment.filePath;
  final name = path.substring(path.lastIndexOf('/') + 1);
  return '$name ${comment.rangeLabel}';
}

/// The line number a gutter comment targets: the new side's, else the old side's.
int? lineNumberOf(DiffLine line) => line.newNumber ?? line.oldNumber;

String _markerOf(List<DiffLine> selected) {
  final kind = selected.first.kind;
  if (kind != DiffKind.added && kind != DiffKind.removed) return '';
  return selected.every((line) => line.kind == kind) ? _signOf(kind) : '';
}

String _signOf(DiffKind kind) => switch (kind) {
  DiffKind.added => '+',
  DiffKind.removed => '-',
  DiffKind.context || DiffKind.hunk => ' ',
};
