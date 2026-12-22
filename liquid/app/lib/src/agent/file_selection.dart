import 'dart:math' as math;

import 'package:flutter/material.dart';

import '../controls.dart';
import '../diff/review_comments.dart';
import '../editing/lines.dart';
import '../highlight.dart';
import '../rust/api/session.dart';
import '../theme/icons.dart';
import '../theme/tokens.g.dart';

typedef LineRange = ({int start, int end});

const linesChanged = 'These lines changed';

String fileRangeLabel(LineRange lines) => lines.start == lines.end
    ? 'L${lines.start}'
    : 'L${lines.start} to L${lines.end}';

LineRange movedRange(
  LineRange range,
  Lines before,
  TextChange change,
  Lines after,
) {
  final (:start, :removed, :inserted) = change;
  final end = start + removed.length;
  final by = inserted.length - removed.length;
  final from = before.startOf(range.start - 1);
  final to = before.endOf(range.end - 1);
  final first = after.lineAt(
    from < start
        ? from
        : from >= end
        ? from + by
        : start,
  );
  final last = after.lineAt(
    to <= start
        ? to
        : to >= end
        ? to + by
        : start + inserted.length,
  );
  return (start: first + 1, end: math.max(first, last) + 1);
}

BridgeReviewComment fileReviewComment(
  String path,
  Lines lines,
  LineRange range,
  String text,
) => BridgeReviewComment(
  sectionId: fileSection(path).id,
  sectionTitle: fileSection(path).title,
  filePath: path,
  startIndex: range.start - 1,
  endIndex: range.end - 1,
  rangeLabel: fileRangeLabel(range),
  text: text.trim(),
  diff: lines.text.substring(
    lines.startOf(range.start - 1),
    lines.endOf(range.end - 1),
  ),
  fenceLanguage: languageOf(path),
);

bool commentStands(BridgeReviewComment comment, Lines lines, [int? line]) {
  final at = line ?? comment.startIndex;
  if (at >= lines.count) return false;
  final start = lines.startOf(at);
  final end = start + comment.diff.length;
  return lines.text.startsWith(comment.diff, start) &&
      (end == lines.text.length || lines.text.codeUnitAt(end) == 0x0A);
}

bool Function(BridgeReviewComment) commentShownIn(String path) {
  final section = fileSection(path).id;
  return (comment) => comment.sectionId == section && comment.text.isNotEmpty;
}

List<BridgeReviewComment> foundComments(
  List<BridgeReviewComment> comments,
  String path,
  Lines lines,
) {
  final shown = commentShownIn(path);
  return [
    for (final comment in comments)
      if (!shown(comment) || commentStands(comment, lines))
        comment
      else
        _found(comment, lines) ?? comment,
  ];
}

BridgeReviewComment? _found(BridgeReviewComment comment, Lines lines) {
  int? nearest;
  for (var line = 0; line < lines.count; line++) {
    if (!commentStands(comment, lines, line)) continue;
    final away = (line - comment.startIndex).abs();
    if (nearest != null && away >= (nearest - comment.startIndex).abs()) break;
    nearest = line;
  }
  if (nearest == null) return null;
  final count = '\n'.allMatches(comment.diff).length + 1;
  return fileReviewComment(comment.filePath, lines, (
    start: nearest + 1,
    end: nearest + count,
  ), comment.text);
}

List<BridgeReviewComment> movedComments(
  List<BridgeReviewComment> comments,
  String path,
  Lines before,
  TextChange change,
  Lines after,
) {
  final shown = commentShownIn(path);
  return foundComments(
    [
      for (final comment in comments)
        shown(comment) && commentStands(comment, before)
            ? fileReviewComment(
                path,
                after,
                movedRange(
                  (start: comment.startIndex + 1, end: comment.endIndex + 1),
                  before,
                  change,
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
