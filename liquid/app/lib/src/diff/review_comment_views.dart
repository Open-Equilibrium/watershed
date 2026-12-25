import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';

import '../controls.dart';
import '../pasted_keys/key_pastes.dart';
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
  final TextEditingController? text,
}) extends StatefulWidget {
  @override
  State<ReviewCommentBox> createState() => _ReviewCommentBoxState();
}

class _ReviewCommentBoxState() extends State<ReviewCommentBox> {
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

  void _quote() => _text.text.trim().isEmpty ? widget.onQuote!() : _send();

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final modifier = defaultTargetPlatform == .macOS ? '⌘' : 'Ctrl';
    return CallbackShortcuts(
      bindings: {
        const SingleActivator(.enter, meta: true): _send,
        const SingleActivator(.enter, control: true): _send,
        const SingleActivator(.escape): widget.onCancel,
      },
      child: Container(
        padding: const .all(WsMetrics.space3),
        decoration: roundedBox(ws.surface, border: ws.border),
        child: Column(
          crossAxisAlignment: .stretch,
          children: [
            Semantics(
              label: 'Comment on lines ${widget.rangeLabel}',
              textField: true,
              child: WithoutKeys(
                builder: (keys) => TextField(
                  key: const Key('diff-comment-field'),
                  controller: _text,
                  autofocus: true,
                  minLines: 2,
                  maxLines: 6,
                  decoration: const InputDecoration(
                    hintText: 'Add a comment…',
                    isDense: true,
                    border: .none,
                  ),
                  inputFormatters: [keys],
                  contextMenuBuilder: keys.menu,
                ),
              ),
            ),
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
                GhostButton(label: 'Cancel', onPressed: widget.onCancel),
                if (widget.onQuote != null)
                  GhostButton(
                    label: 'Quote',
                    icon: LucideIcons.quote,
                    onPressed: _quote,
                  ),
                ValueListenableBuilder(
                  valueListenable: _text,
                  builder: (context, typed, _) => PrimaryButton(
                    label: widget.submitLabel,
                    onPressed: typed.text.trim().isEmpty ? null : _send,
                    disabledReason: 'Write something first',
                  ),
                ),
              ],
            ),
          ],
        ),
      ),
    );
  }
}
