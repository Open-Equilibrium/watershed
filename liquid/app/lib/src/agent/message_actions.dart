import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../controls.dart';
import '../format.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

class HoverActions extends StatefulWidget {
  const HoverActions({
    super.key,
    required this.end,
    required this.message,
    required this.actions,
    this.alwaysVisible = false,
  });

  final bool end;
  final Widget message;
  final List<Widget> actions;
  final bool alwaysVisible;

  @override
  State<HoverActions> createState() => _HoverActionsState();
}

class _HoverActionsState extends State<HoverActions> {
  bool _hovered = false;

  @override
  Widget build(BuildContext context) => MouseRegion(
    onEnter: (_) => setState(() => _hovered = true),
    onExit: (_) => setState(() => _hovered = false),
    child: Column(
      crossAxisAlignment: widget.end
          ? CrossAxisAlignment.end
          : CrossAxisAlignment.start,
      children: [
        widget.message,
        Opacity(
          opacity: _hovered || widget.alwaysVisible ? 1 : 0,
          child: IgnorePointer(
            ignoring: !_hovered && !widget.alwaysVisible,
            child: Wrap(
              alignment: widget.end ? WrapAlignment.end : WrapAlignment.start,
              crossAxisAlignment: WrapCrossAlignment.center,
              children: widget.actions,
            ),
          ),
        ),
      ],
    ),
  );
}

class CopyMessage extends StatelessWidget {
  const CopyMessage(this.text, {super.key});

  final String text;

  @override
  Widget build(BuildContext context) => LiquidIconButton(
    icon: LucideIcons.copy,
    tooltip: 'Copy message',
    onPressed: () => unawaited(Clipboard.setData(ClipboardData(text: text))),
  );
}

class CopyPromptLink extends StatelessWidget {
  const CopyPromptLink(this.link, {super.key});

  final String link;

  @override
  Widget build(BuildContext context) => LiquidIconButton(
    icon: LucideIcons.link,
    tooltip: 'Copy prompt link',
    onPressed: () => unawaited(Clipboard.setData(ClipboardData(text: link))),
  );
}

class OpenAutomation extends StatelessWidget {
  const OpenAutomation({super.key, required this.onOpen});

  final VoidCallback onOpen;

  @override
  Widget build(BuildContext context) => InkWell(
    onTap: onOpen,
    borderRadius: BorderRadius.circular(WsMetrics.radius),
    child: Text('Open automation', style: smallStyle(context.ws.textMuted)),
  );
}

class MessageTime extends StatelessWidget {
  const MessageTime(this.atMs, {super.key, required this.now});

  final int atMs;
  final DateTime now;

  @override
  Widget build(BuildContext context) {
    final at = DateTime.fromMillisecondsSinceEpoch(atMs);
    return Tooltip(
      message: formatFullTime(at),
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space2),
        child: Text(
          formatDayAware(at, now),
          style: smallStyle(context.ws.textMuted),
        ),
      ),
    );
  }
}
