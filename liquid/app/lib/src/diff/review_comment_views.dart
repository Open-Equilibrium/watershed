import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../controls.dart';
import '../rust/api/session.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

class ReviewCommentBlock extends StatelessWidget {
  const ReviewCommentBlock({
    super.key,
    required this.comment,
    required this.onDelete,
    this.note,
  });

  final BridgeReviewComment comment;
  final VoidCallback onDelete;
  final String? note;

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
                if (note case final note?)
                  Text(
                    note,
                    style: TextStyle(
                      color: ws.textMuted,
                      fontSize: WsMetrics.fsSmall,
                      fontWeight: WsMetrics.fwMedium,
                    ),
                  ),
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
            tooltip: note == null ? 'Delete comment' : 'Discard this comment',
            onPressed: onDelete,
          ),
        ],
      ),
    );
  }
}

class ReviewCommentBox extends StatefulWidget {
  const ReviewCommentBox({
    super.key,
    required this.rangeLabel,
    required this.onCancel,
    required this.onComment,
    this.submitLabel = 'Comment',
    this.text,
  });

  final TextEditingController? text;

  final String rangeLabel;
  final String submitLabel;
  final VoidCallback onCancel;
  final ValueChanged<String> onComment;

  @override
  State<ReviewCommentBox> createState() => _ReviewCommentBoxState();
}

class _ReviewCommentBoxState extends State<ReviewCommentBox> {
  final _own = TextEditingController();

  TextEditingController get _text => widget.text ?? _own;

  @override
  void dispose() {
    _own.dispose();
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
                PrimaryButton(label: widget.submitLabel, onPressed: _send),
              ],
            ),
          ],
        ),
      ),
    );
  }
}
