import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../controls.dart';
import '../rust/api/session.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'review_comments.dart';

/// A saved diff comment under its last line: its text, its range and Delete.
class ReviewCommentBlock extends StatelessWidget {
  const ReviewCommentBlock({
    super.key,
    required this.comment,
    required this.onDelete,
  });

  final BridgeReviewComment comment;
  final VoidCallback onDelete;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Container(
      padding: const EdgeInsets.all(WsMetrics.space3),
      decoration: BoxDecoration(
        color: ws.surface,
        border: Border.all(color: ws.border),
        borderRadius: BorderRadius.circular(WsMetrics.radiusMd),
      ),
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Expanded(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(comment.text),
                Text(
                  comment.rangeLabel,
                  style: TextStyle(
                    color: ws.textMuted,
                    fontSize: WsMetrics.fsSmall,
                  ),
                ),
              ],
            ),
          ),
          LiquidIconButton(
            icon: LucideIcons.trash,
            tooltip: 'Delete comment',
            onPressed: onDelete,
          ),
        ],
      ),
    );
  }
}

/// The comment being written under the selected lines: a field, Cancel and Comment.
class ReviewCommentBox extends StatefulWidget {
  const ReviewCommentBox({
    super.key,
    required this.rangeLabel,
    required this.onCancel,
    required this.onComment,
  });

  final String rangeLabel;
  final VoidCallback onCancel;
  final ValueChanged<String> onComment;

  @override
  State<ReviewCommentBox> createState() => _ReviewCommentBoxState();
}

class _ReviewCommentBoxState extends State<ReviewCommentBox> {
  final _text = TextEditingController();

  @override
  void dispose() {
    _text.dispose();
    super.dispose();
  }

  void _send() {
    final text = _text.text.trim();
    if (text.isNotEmpty) widget.onComment(text);
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final modifier = defaultTargetPlatform == TargetPlatform.macOS
        ? '⌘'
        : 'Ctrl';
    return CallbackShortcuts(
      bindings: {
        const SingleActivator(LogicalKeyboardKey.enter, meta: true): _send,
        const SingleActivator(LogicalKeyboardKey.enter, control: true): _send,
        const SingleActivator(LogicalKeyboardKey.escape): widget.onCancel,
      },
      child: Container(
        padding: const EdgeInsets.all(WsMetrics.space3),
        decoration: BoxDecoration(
          color: ws.surface,
          border: Border.all(color: ws.border),
          borderRadius: BorderRadius.circular(WsMetrics.radiusMd),
        ),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Semantics(
              label: 'Comment on lines ${widget.rangeLabel}',
              textField: true,
              child: TextField(
                key: const Key('diff-comment-field'),
                controller: _text,
                autofocus: true,
                minLines: 2,
                maxLines: 6,
                decoration: const InputDecoration(
                  hintText: 'Add a comment…',
                  isDense: true,
                  border: InputBorder.none,
                ),
              ),
            ),
            Wrap(
              alignment: WrapAlignment.end,
              crossAxisAlignment: WrapCrossAlignment.center,
              spacing: WsMetrics.space2,
              runSpacing: WsMetrics.space2,
              children: [
                Text(
                  '$modifier + Enter to send',
                  style: TextStyle(
                    color: ws.textFaint,
                    fontSize: WsMetrics.fsSmall,
                  ),
                ),
                GhostButton(label: 'Cancel', onPressed: widget.onCancel),
                PrimaryButton(label: 'Comment', onPressed: _send),
              ],
            ),
          ],
        ),
      ),
    );
  }
}

/// The composer's chips for the diff comments it sends with its next message.
class ReviewCommentChips extends StatelessWidget {
  const ReviewCommentChips({
    super.key,
    required this.comments,
    required this.onRemove,
  });

  final List<BridgeReviewComment> comments;
  final ValueChanged<BridgeReviewComment> onRemove;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Wrap(
      spacing: WsMetrics.space2,
      runSpacing: WsMetrics.space2,
      children: [
        for (final comment in comments)
          Container(
            padding: const EdgeInsets.only(left: WsMetrics.space3),
            decoration: BoxDecoration(
              color: ws.subtle,
              borderRadius: BorderRadius.circular(WsMetrics.radiusMd),
            ),
            child: Row(
              mainAxisSize: MainAxisSize.min,
              children: [
                Text(reviewCommentLabel(comment)),
                LiquidIconButton(
                  icon: LucideIcons.x,
                  tooltip: 'Remove ${reviewCommentLabel(comment)}',
                  onPressed: () => onRemove(comment),
                ),
              ],
            ),
          ),
      ],
    );
  }
}
