import 'package:flutter/material.dart';

import '../controls.dart';
import '../diff/review_comments.dart';
import '../highlight.dart';
import '../rust/api/session.dart';
import '../theme/icons.dart';
import '../theme/tokens.g.dart';

typedef LineRange = ({int start, int end});

String fileRangeLabel(LineRange lines) => lines.start == lines.end
    ? 'L${lines.start}'
    : 'L${lines.start} to L${lines.end}';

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
