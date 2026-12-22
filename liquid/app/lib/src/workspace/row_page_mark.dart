import 'package:flutter/material.dart';

import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

class RowPageMark extends StatelessWidget {
  const RowPageMark({super.key, this.size = 14});

  final double size;

  @override
  Widget build(BuildContext context) => Tooltip(
    message: 'Has a Page',
    child: Icon(LucideIcons.fileText, size: size, color: context.ws.textFaint),
  );
}

class RowTitle extends StatelessWidget {
  const RowTitle({
    super.key,
    required this.page,
    required this.child,
    this.onOpen,
  });

  final bool page;
  final Widget child;
  final VoidCallback? onOpen;

  @override
  Widget build(BuildContext context) => page || onOpen != null
      ? Row(
          children: [
            if (page) ...[
              const RowPageMark(),
              const SizedBox(width: WsMetrics.space2),
            ],
            Expanded(child: child),
            if (onOpen case final open?) ...[
              const SizedBox(width: WsMetrics.space1),
              _OpenRow(open),
            ],
          ],
        )
      : child;
}

class _OpenRow extends StatelessWidget {
  const _OpenRow(this.onOpen);

  final VoidCallback onOpen;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Semantics(
      button: true,
      child: GestureDetector(
        key: const Key('open row'),
        behavior: HitTestBehavior.opaque,
        onTap: onOpen,
        child: Container(
          height: 22,
          padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space2),
          decoration: roundedBox(ws.surface, border: ws.borderStrong),
          child: Row(
            mainAxisSize: MainAxisSize.min,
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
