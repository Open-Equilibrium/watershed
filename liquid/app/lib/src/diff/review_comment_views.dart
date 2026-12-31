import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';

import '../comment_field.dart';
import '../comment_draft.dart';
import '../controls.dart';
import '../rust/api/session.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

class const ReviewCommentBlock({
  super.key,
  required final BridgeReviewComment comment,
  required final VoidCallback onDelete,
  final String? note,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Container(
      padding: const .all(WsMetrics.space3),
      decoration: roundedBox(ws.surface, border: ws.border),
      child: Row(
        crossAxisAlignment: .start,
        children: [
          Expanded(
            child: Column(
              crossAxisAlignment: .start,
              children: [
                if (note case final note?)
                  Text(
                    note,
                    style: smallStyle(ws.textMuted, WsMetrics.fwMedium),
                  ),
                Text(comment.text),
                Text(comment.rangeLabel, style: smallStyle(ws.textMuted)),
              ],
            ),
          ),
          LiquidIconButton(
            icon: LucideIcons.trash,
            tooltip: note == null ? 'Delete comment' : 'Discard this comment',
            onPressed: onDelete,
          ),
        ],
      ),
    );
  }
}

class const ReviewCommentBox({
  super.key,
  required final String rangeLabel,
  required final VoidCallback onCancel,
  required final ValueChanged<String> onComment,
  final VoidCallback? onQuote,
  final String submitLabel = 'Comment',
  final bool changed = false,
  final (Map<Object, CommentDraft>, Object)? text,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final modifier = defaultTargetPlatform == .macOS ? '⌘' : 'Ctrl';
    return CommentField(
      fieldKey: const Key('diff-comment-field'),
      draft: text,
      hint: 'Add a comment…',
      label: 'Comment on lines $rangeLabel',
      send: submitLabel,
      onSend: (text) {
        onComment(text);
        return true;
      },
      onCancel: onCancel,
      autofocus: true,
      minLines: 2,
      maxLines: 6,
      style: Theme.of(context).textTheme.bodyLarge,
      decoration: const InputDecoration(isDense: true, border: .none),
      layout: (text, field, send) => Container(
        padding: const .all(WsMetrics.space3),
        decoration: roundedBox(ws.surface, border: ws.border),
        child: Column(
          crossAxisAlignment: .stretch,
          children: [
            if (changed)
              Text(
                'Its line changed',
                key: const Key('changed line'),
                style: smallStyle(ws.warning),
              ),
            field,
            Wrap(
              alignment: .end,
              crossAxisAlignment: .center,
              spacing: WsMetrics.space2,
              runSpacing: WsMetrics.space2,
              children: [
                Text(
                  '$modifier + Enter to send',
                  style: smallStyle(ws.textFaint),
                ),
                GhostButton(label: 'Cancel', onPressed: onCancel),
                if (onQuote case final quote?)
                  GhostButton(
                    label: 'Quote',
                    icon: LucideIcons.quote,
                    onPressed: () => switch (text.text.trim()) {
                      '' => quote(),
                      final said => onComment(said),
                    },
                  ),
                send,
              ],
            ),
          ],
        ),
      ),
    );
  }
}
