import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../browser/browser_pick.dart';
import '../controls.dart';
import '../rust/api/session.dart';
import 'browser_style_panel.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'key_pastes.dart';

const _boxWidth = 352.0;
const browserAnnotationArmDelay = Duration(milliseconds: 300);

class BrowserAnnotationBox extends StatefulWidget {
  const BrowserAnnotationBox({
    super.key,
    required this.elements,
    required this.targets,
    this.capturing = false,
    this.style = const {},
    this.onStyle,
    required this.onAttach,
    required this.onSend,
    required this.onCancel,
  });

  final List<BridgePreviewElement> elements;
  final BrowserPickTargets targets;
  final bool capturing;
  final Map<String, String> style;
  final BrowserStyleEdit? onStyle;
  final ValueChanged<String> onAttach;
  final ValueChanged<String> onSend;
  final VoidCallback onCancel;

  @override
  State<BrowserAnnotationBox> createState() => _BrowserAnnotationBoxState();
}

class _BrowserAnnotationBoxState extends State<BrowserAnnotationBox> {
  final _comment = TextEditingController();
  final _commentFocus = FocusNode(debugLabel: 'browser annotation comment');
  Timer? _arming;
  bool _armed = false;
  var _expanded = false;

  @override
  void initState() {
    super.initState();
    _arm();
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _commentFocus.requestFocus();
    });
  }

  @override
  void didUpdateWidget(BrowserAnnotationBox old) {
    super.didUpdateWidget(old);
    if (!identical(old.elements, widget.elements) ||
        old.targets != widget.targets) {
      _arm();
    }
  }

  void _arm() {
    _armed = false;
    _arming?.cancel();
    _arming = Timer(browserAnnotationArmDelay, () => _armed = true);
  }

  void _attach() {
    if (_armed) widget.onAttach(_comment.text);
  }

  void _send() {
    if (_armed) widget.onSend(_comment.text);
  }

  @override
  void dispose() {
    _arming?.cancel();
    _comment.dispose();
    _commentFocus.dispose();
    super.dispose();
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
        width: _boxWidth,
        padding: const EdgeInsets.all(WsMetrics.space3),
        decoration: roundedBox(ws.surface, border: ws.border),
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
                    if (widget.targets.regions + widget.targets.strokes > 0)
                      Text(
                        browserTargetSummary((
                          elements: 0,
                          regions: widget.targets.regions,
                          strokes: widget.targets.strokes,
                        )),
                        style: TextStyle(color: ws.textMuted),
                      ),
                  ],
                ),
              ),
            ),
            Row(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                LiquidIconButton(
                  icon: LucideIcons.slidersHorizontal,
                  tooltip: 'Expand annotation editor',
                  on: _expanded,
                  disabledReason: 'Select an element first.',
                  onPressed: widget.elements.isEmpty
                      ? null
                      : () => setState(() => _expanded = !_expanded),
                ),
                const SizedBox(width: WsMetrics.space2),
                Expanded(child: _commentField()),
              ],
            ),
            if (_expanded && widget.elements.isNotEmpty)
              BrowserStylePanel(
                key: ValueKey(
                  '${widget.elements.first.tagName} ${widget.elements.first.selector}',
                ),
                style: widget.style,
                size: Size(
                  widget.elements.first.rect.width,
                  widget.elements.first.rect.height,
                ),
                onEdit: (property, value) =>
                    widget.onStyle?.call(property, value),
              ),
            Align(
              alignment: Alignment.centerRight,
              child: Tooltip(
                message: 'Attach annotation and screenshot (Enter). Send with Cmd/Ctrl+Enter.',
                child: PrimaryButton(
                  key: const Key('browser annotation attach'),
                  label: widget.capturing ? 'Capturing…' : 'Attach',
                  onPressed: _attach,
                ),
              ),
            ),
          ],
        ),
      ),
    );
  }

  Widget _commentField() => WithoutKeys(
    builder: (keys) => TextField(
      key: const Key('browser annotation comment'),
      controller: _comment,
      focusNode: _commentFocus,
      minLines: 1,
      maxLines: 4,
      contextMenuBuilder: keys.menu,
      inputFormatters: [
        keys,
        LengthLimitingTextInputFormatter(browserCommentMax),
      ],
      decoration: const InputDecoration(
        hintText: 'Describe the change…',
        isDense: true,
        border: InputBorder.none,
      ),
    ),
  );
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

class BrowserAnnotationTools extends StatelessWidget {
  const BrowserAnnotationTools({
    super.key,
    required this.tool,
    required this.onTool,
  });

  final BrowserPickTool tool;
  final ValueChanged<BrowserPickTool> onTool;

  @override
  Widget build(BuildContext context) => FloatingPanel(
    padding: const EdgeInsets.all(WsMetrics.space1),
    child: Row(
      mainAxisSize: MainAxisSize.min,
      children: [
        for (final candidate in BrowserPickTool.values)
          Tooltip(
            message: candidate.tooltip,
            child: GhostButton(
              label: candidate.label,
              on: candidate == tool,
              onPressed: () => onTool(candidate),
            ),
          ),
      ],
    ),
  );
}
