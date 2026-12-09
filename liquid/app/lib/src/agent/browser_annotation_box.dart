import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../browser/browser_pick.dart';
import '../controls.dart';
import '../rust/api/session.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

const _boxWidth = 352.0;

class BrowserAnnotationBox extends StatefulWidget {
  const BrowserAnnotationBox({
    super.key,
    required this.elements,
    required this.onAttach,
    required this.onSend,
    required this.onCancel,
  });

  final List<BridgePreviewElement> elements;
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
        width: _boxWidth,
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
            ConstrainedBox(
              constraints: const BoxConstraints(maxHeight: 120),
              child: SingleChildScrollView(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    for (final element in widget.elements)
                      _ElementRow(element: element),
                  ],
                ),
              ),
            ),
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
              child: Tooltip(
                message: 'Attach annotation (Enter). Send with Cmd/Ctrl+Enter.',
                child: PrimaryButton(
                  key: const Key('browser annotation attach'),
                  label: 'Attach',
                  onPressed: () => widget.onAttach(_comment.text),
                ),
              ),
            ),
          ],
        ),
      ),
    );
  }
}

class _ElementRow extends StatelessWidget {
  const _ElementRow({required this.element});

  final BridgePreviewElement element;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Padding(
      padding: const EdgeInsets.only(bottom: WsMetrics.space1),
      child: Row(
        children: [
          Text(element.tagName, style: monoStyle(context, color: ws.textMuted)),
          const SizedBox(width: WsMetrics.space2),
          Expanded(
            child: Text(
              browserExcerpt(element.htmlPreview),
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: TextStyle(color: ws.text),
            ),
          ),
        ],
      ),
    );
  }
}
