import 'package:flutter/material.dart';

import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'comments.dart' show CommentCount;

class const RowPageMark({super.key, final double size = 14})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Tooltip(
    message: 'Has a Page',
    child: Icon(LucideIcons.fileText, size: size, color: context.ws.textFaint),
  );
}

class const RowTitle({
  super.key,
  required final bool page,
  final int comments = 0,
  required final Widget child,
  final VoidCallback? onOpen,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => page || comments > 0 || onOpen != null
      ? Row(
          children: [
            if (page) ...[
              const RowPageMark(),
              const SizedBox(width: WsMetrics.space2),
            ],
            Expanded(child: child),
            if (comments > 0) ...[
              const SizedBox(width: WsMetrics.space1),
              CommentCount(comments),
            ],
            if (onOpen case final open?) ...[
              const SizedBox(width: WsMetrics.space1),
              _OpenRow(open),
            ],
          ],
        )
      : child;
}

class const _OpenRow(final VoidCallback onOpen) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Semantics(
      button: true,
      child: GestureDetector(
        key: const Key('open row'),
        behavior: .opaque,
        onTap: onOpen,
        child: Container(
          height: 22,
          padding: const .symmetric(horizontal: WsMetrics.space2),
          decoration: roundedBox(ws.surface, border: ws.borderStrong),
          child: Row(
            mainAxisSize: .min,
            children: [
              Icon(LucideIcons.maximize2, size: 12, color: ws.text),
              const SizedBox(width: WsMetrics.space1),
              Text('Open', style: smallStyle(ws.text)),
            ],
          ),
        ),
      ),
    );
  }
}
