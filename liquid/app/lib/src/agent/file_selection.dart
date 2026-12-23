import 'dart:math' as math;

import 'package:flutter/material.dart';

import '../controls.dart';
import '../diff/review_comments.dart';
import '../highlight.dart';
import '../rust/api/session.dart';
import '../theme/icons.dart';
import '../theme/tokens.g.dart';

typedef LineRange = ({int start, int end});

const linesChanged = 'These lines changed';

String fileRangeLabel(LineRange lines) => lines.start == lines.end
    ? 'L${lines.start}'
    : 'L${lines.start} to L${lines.end}';

LineRange movedRange(LineRange lines, String before, String after) {
  final shorter = math.min(before.length, after.length);
  var head = 0;
  while (head < shorter && before[head] == after[head]) {
    head++;
  }
  var tail = 0;
  while (tail < shorter - head &&
      before[before.length - 1 - tail] == after[after.length - 1 - tail]) {
    tail++;
  }
  final changedTo = before.length - tail;
  final shift = after.length - before.length;
  final starts = [
    0,
    for (final end in '\n'.allMatches(before)) end.end,
    before.length + 1,
  ];
  final from = starts[lines.start - 1];
  final to = starts[lines.end] - 1;
  final start = from < head
      ? from
      : from >= changedTo
      ? from + shift
      : head;
  final end = to <= head
      ? to
      : to >= changedTo
      ? to + shift
      : after.length - tail;
  int lineAt(int offset) =>
      '\n'.allMatches(after.substring(0, offset)).length + 1;
  return (start: lineAt(start), end: math.max(lineAt(start), lineAt(end)));
}

BridgeReviewComment fileReviewComment(
  String path,
  String contents,
  LineRange lines,
  String text,
) => BridgeReviewComment(
  sectionId: fileSection(path).id,
  sectionTitle: fileSection(path).title,
  filePath: path,
  startIndex: lines.start - 1,
  endIndex: lines.end - 1,
  rangeLabel: fileRangeLabel(lines),
  text: text.trim(),
  diff: contents.split('\n').sublist(lines.start - 1, lines.end).join('\n'),
  fenceLanguage: languageOf(path),
);

List<int> _lineStarts(String text) => [
  0,
  for (final end in '\n'.allMatches(text)) end.end,
];

bool commentStands(
  BridgeReviewComment comment,
  String text,
  List<int> starts, [
  int? line,
]) {
  final at = line ?? comment.startIndex;
  if (at >= starts.length) return false;
  final end = starts[at] + comment.diff.length;
  return text.startsWith(comment.diff, starts[at]) &&
      (end == text.length || text[end] == '\n');
}

bool Function(BridgeReviewComment) commentShownIn(String path) {
  final section = fileSection(path).id;
  return (comment) => comment.sectionId == section && comment.text.isNotEmpty;
}

List<BridgeReviewComment> foundComments(
  List<BridgeReviewComment> comments,
  String path,
  String text,
) {
  final shown = commentShownIn(path);
  final starts = _lineStarts(text);
  return [
    for (final comment in comments)
      if (!shown(comment) || commentStands(comment, text, starts))
        comment
      else
        _found(comment, text, starts) ?? comment,
  ];
}

BridgeReviewComment? _found(
  BridgeReviewComment comment,
  String text,
  List<int> starts,
) {
  int? nearest;
  for (var line = 0; line < starts.length; line++) {
    if (!commentStands(comment, text, starts, line)) continue;
    final away = (line - comment.startIndex).abs();
    if (nearest != null && away >= (nearest - comment.startIndex).abs()) break;
    nearest = line;
  }
  if (nearest == null) return null;
  final lines = '\n'.allMatches(comment.diff).length + 1;
  return fileReviewComment(comment.filePath, text, (
    start: nearest + 1,
    end: nearest + lines,
  ), comment.text);
}

List<BridgeReviewComment> movedComments(
  List<BridgeReviewComment> comments,
  String path,
  String before,
  String after,
) {
  final shown = commentShownIn(path);
  final starts = _lineStarts(before);
  return foundComments(
    [
      for (final comment in comments)
        shown(comment) && commentStands(comment, before, starts)
            ? fileReviewComment(
                path,
                after,
                movedRange(
                  (start: comment.startIndex + 1, end: comment.endIndex + 1),
                  before,
                  after,
                ),
                comment.text,
              )
            : comment,
    ],
    path,
    after,
  );
}

class FileSelectionBar extends StatelessWidget {
  const FileSelectionBar({
    super.key,
    required this.onQuote,
    required this.onComment,
  });

  static const height = 40.0;

  final VoidCallback onQuote;
  final VoidCallback onComment;

  @override
  Widget build(BuildContext context) => Semantics(
    container: true,
    label: 'Selection actions',
    child: FloatingPanel(
      padding: const EdgeInsets.all(WsMetrics.space1),
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          Tooltip(
            message: 'Quote selection in composer',
            child: GhostButton(
              label: 'Quote',
              icon: LucideIcons.quote,
              onPressed: onQuote,
            ),
          ),
          Tooltip(
            message: 'Comment on selection',
            child: GhostButton(
              label: 'Comment',
              icon: LucideIcons.messageCircle,
              onPressed: onComment,
            ),
          ),
        ],
      ),
    ),
  );
}
