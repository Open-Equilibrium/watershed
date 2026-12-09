import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../browser/browser_pick.dart';
import '../controls.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

class BrowserAnnotationBox extends StatefulWidget {
  const BrowserAnnotationBox({
    super.key,
    required this.onAttach,
    required this.onSend,
    required this.onCancel,
  });

  final ValueChanged<String> onAttach;
  final ValueChanged<String> onSend;
  final VoidCallback onCancel;

  @override
  State<BrowserAnnotationBox> createState() => _BrowserAnnotationBoxState();
}

class _BrowserAnnotationBoxState extends State<BrowserAnnotationBox> {
  final _comment = TextEditingController();
  final _commentFocus = FocusNode(debugLabel: 'browser annotation comment');

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _commentFocus.requestFocus();
    });
  }

  @override
  void dispose() {
    _comment.dispose();
    _commentFocus.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return CallbackShortcuts(
      bindings: {
        const SingleActivator(LogicalKeyboardKey.enter): () =>
            widget.onAttach(_comment.text),
        const SingleActivator(LogicalKeyboardKey.enter, meta: true): () =>
            widget.onSend(_comment.text),
        const SingleActivator(LogicalKeyboardKey.enter, control: true): () =>
            widget.onSend(_comment.text),
        const SingleActivator(LogicalKeyboardKey.escape): widget.onCancel,
      },
      child: Container(
        key: const Key('browser annotation box'),
        padding: const EdgeInsets.all(WsMetrics.space3),
        decoration: BoxDecoration(
          color: ws.surface,
          border: Border.all(color: ws.border),
          borderRadius: BorderRadius.circular(WsMetrics.radiusMd),
        ),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            TextField(
              key: const Key('browser annotation comment'),
              controller: _comment,
              focusNode: _commentFocus,
              minLines: 1,
              maxLines: 4,
              inputFormatters: [
                LengthLimitingTextInputFormatter(browserCommentMax),
              ],
              decoration: const InputDecoration(
                hintText: 'Describe the change…',
                isDense: true,
                border: InputBorder.none,
              ),
            ),
            Align(
              alignment: Alignment.centerRight,
              child: Wrap(
                spacing: WsMetrics.space2,
                children: [
                  SecondaryButton(
                    key: const Key('browser annotation send'),
                    label: 'Send',
                    onPressed: () => widget.onSend(_comment.text),
                  ),
                  PrimaryButton(
                    key: const Key('browser annotation attach'),
                    label: 'Attach',
                    onPressed: () => widget.onAttach(_comment.text),
                  ),
                ],
              ),
            ),
          ],
        ),
      ),
    );
  }
}
