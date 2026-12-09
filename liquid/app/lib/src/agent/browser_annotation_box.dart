import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../browser/browser_pick.dart';
import '../browser/browser_viewport.dart';
import '../controls.dart';
import '../rust/api/session.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'browser_device_toolbar.dart';

const _boxWidth = 360.0;
const _gap = 8.0;

Rect? annotationAnchor(List<BridgePreviewElement> elements) {
  if (elements.isEmpty) return null;
  return elements
      .map(
        (element) => Rect.fromLTWH(
          element.rect.x,
          element.rect.y,
          element.rect.width,
          element.rect.height,
        ),
      )
      .reduce((union, rect) => union.expandToInclude(rect));
}

class BrowserAnnotationBox extends StatefulWidget {
  const BrowserAnnotationBox({
    super.key,
    required this.enabled,
    required this.onAttach,
    required this.onSend,
    required this.onCancel,
  });

  final bool enabled;
  final ValueChanged<String> onAttach;
  final ValueChanged<String> onSend;
  final VoidCallback onCancel;

  @override
  State<BrowserAnnotationBox> createState() => _BrowserAnnotationBoxState();
}

class _BrowserAnnotationBoxState extends State<BrowserAnnotationBox> {
  final _comment = TextEditingController();
  final _commentFocus = FocusNode(debugLabel: 'browser annotation comment');
  var _focusedOnce = false;

  @override
  void initState() {
    super.initState();
    _focusWhenFirstEnabled();
  }

  @override
  void didUpdateWidget(BrowserAnnotationBox old) {
    super.didUpdateWidget(old);
    _focusWhenFirstEnabled();
  }

  void _focusWhenFirstEnabled() {
    if (!widget.enabled || _focusedOnce) return;
    _focusedOnce = true;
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

  void _attach() {
    if (widget.enabled) widget.onAttach(_comment.text);
  }

  void _send() {
    if (widget.enabled) widget.onSend(_comment.text);
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return CallbackShortcuts(
      bindings: {
        const SingleActivator(LogicalKeyboardKey.enter): _attach,
        const SingleActivator(LogicalKeyboardKey.enter, meta: true): _send,
        const SingleActivator(LogicalKeyboardKey.enter, control: true): _send,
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
                    onPressed: widget.enabled ? _send : null,
                    disabledReason: 'Pick an element first.',
                  ),
                  PrimaryButton(
                    key: const Key('browser annotation attach'),
                    label: 'Attach',
                    onPressed: widget.enabled ? _attach : null,
                    disabledReason: 'Pick an element first.',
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

class BrowserAnnotationLayout extends SingleChildLayoutDelegate {
  BrowserAnnotationLayout(this.pageAnchor, this.viewport);

  final Rect pageAnchor;
  final DeviceViewport? viewport;

  Rect _panelAnchor(Size panel) {
    final device = viewport;
    final DeviceFrameFit frame = device == null
        ? (origin: Offset.zero, scale: 1.0)
        : deviceFrameFit(device, panel);
    return Rect.fromLTWH(
      frame.origin.dx + pageAnchor.left * frame.scale,
      frame.origin.dy + pageAnchor.top * frame.scale,
      pageAnchor.width * frame.scale,
      pageAnchor.height * frame.scale,
    );
  }

  @override
  BoxConstraints getConstraintsForChild(BoxConstraints constraints) {
    final width = math.max(
      0.0,
      math.min(_boxWidth, constraints.maxWidth - 2 * _gap),
    );
    return BoxConstraints(
      minWidth: width,
      maxWidth: width,
      maxHeight: constraints.maxHeight,
    );
  }

  @override
  Offset getPositionForChild(Size size, Size childSize) {
    final anchor = _panelAnchor(size);
    final candidates = [
      Offset(anchor.right + _gap, anchor.top),
      Offset(anchor.left - childSize.width - _gap, anchor.top),
      Offset(anchor.right - childSize.width, anchor.bottom + _gap),
      Offset(
        anchor.right - childSize.width,
        anchor.top - childSize.height - _gap,
      ),
    ];
    double overflow(Offset at) =>
        math.max(0.0, -at.dx) +
        math.max(0.0, -at.dy) +
        math.max(0.0, at.dx + childSize.width - size.width) +
        math.max(0.0, at.dy + childSize.height - size.height);
    final best = candidates.reduce(
      (current, candidate) =>
          overflow(candidate) < overflow(current) ? candidate : current,
    );
    return Offset(
      best.dx.clamp(0.0, math.max(0.0, size.width - childSize.width)),
      best.dy.clamp(0.0, math.max(0.0, size.height - childSize.height)),
    );
  }

  @override
  bool shouldRelayout(BrowserAnnotationLayout old) =>
      old.pageAnchor != pageAnchor || old.viewport != viewport;
}
