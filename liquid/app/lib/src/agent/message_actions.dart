import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../controls.dart';
import '../format.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

class const HoverActions({
  super.key,
  required final bool end,
  required final Widget message,
  required final List<Widget> actions,
  final bool alwaysVisible = false,
}) extends StatefulWidget {
  @override
  State<HoverActions> createState() => _HoverActionsState();
}

class _HoverActionsState() extends State<HoverActions> {
  bool _hovered = false;

  @override
  Widget build(BuildContext context) => MouseRegion(
    onEnter: (_) => setState(() => _hovered = true),
    onExit: (_) => setState(() => _hovered = false),
    child: Column(
      crossAxisAlignment: widget.end ? .end : .start,
      children: [
        widget.message,
        Opacity(
          opacity: _hovered || widget.alwaysVisible ? 1 : 0,
          child: IgnorePointer(
            ignoring: !_hovered && !widget.alwaysVisible,
            child: Wrap(
              alignment: widget.end ? .end : .start,
              crossAxisAlignment: .center,
              children: widget.actions,
            ),
          ),
        ),
      ],
    ),
  );
}

class const CopyMessage(final String text, {super.key})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) => LiquidIconButton(
    icon: LucideIcons.copy,
    tooltip: 'Copy message',
    onPressed: () => unawaited(Clipboard.setData(ClipboardData(text: text))),
  );
}

class const CopyPromptLink(final String link, {super.key})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) => LiquidIconButton(
    icon: LucideIcons.link,
    tooltip: 'Copy prompt link',
    onPressed: () => unawaited(Clipboard.setData(ClipboardData(text: link))),
  );
}

class const OpenAutomation({super.key, required final VoidCallback onOpen})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) => InkButton(
    onTap: onOpen,
    borderRadius: .circular(WsMetrics.radius),
    child: Text('Open automation', style: smallStyle(context.ws.textMuted)),
  );
}

class const MessageTime(
  final int atMs, {
  super.key,
  required final DateTime now,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final at = DateTime.fromMillisecondsSinceEpoch(atMs);
    return Tooltip(
      message: formatFullTime(at),
      child: Padding(
        padding: const .symmetric(horizontal: WsMetrics.space2),
        child: Text(
          formatDayAware(at, now),
          style: smallStyle(context.ws.textMuted),
        ),
      ),
    );
  }
}
