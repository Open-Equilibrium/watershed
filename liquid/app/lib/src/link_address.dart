import 'package:flutter/material.dart';

import 'theme/icons.dart';
import 'theme/theme.dart';
import 'theme/tokens.g.dart';

class LinkAddress extends StatelessWidget {
  const LinkAddress({super.key, required this.url, required this.onOpen});

  final String url;
  final VoidCallback? onOpen;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final host = Uri.tryParse(url)?.host ?? '';
    final opens = onOpen != null;
    final content = Row(
      mainAxisSize: MainAxisSize.min,
      children: [
        Text(
          host.isEmpty ? url : host,
          style: uiStyle(ws.text, WsMetrics.fwMedium).copyWith(
            decoration: opens ? TextDecoration.underline : TextDecoration.none,
          ),
        ),
        if (opens)
          Icon(
            LucideIcons.arrowUpRight,
            size: WsMetrics.iconSm,
            color: ws.text,
          ),
      ],
    );
    return Tooltip(
      message: url,
      child: opens
          ? MouseRegion(
              cursor: SystemMouseCursors.click,
              child: GestureDetector(onTap: onOpen, child: content),
            )
          : content,
    );
  }
}
