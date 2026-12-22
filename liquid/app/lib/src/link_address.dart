import 'package:flutter/material.dart';

import 'controls.dart';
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
    final shown = host.isEmpty ? url : host;
    final open = onOpen;
    final content = Row(
      mainAxisSize: MainAxisSize.min,
      children: [
        Flexible(
          child: Text(
            shown,
            style: uiStyle(ws.text, WsMetrics.fwMedium).copyWith(
              decoration: open == null
                  ? TextDecoration.none
                  : TextDecoration.underline,
            ),
          ),
        ),
        if (open != null)
          Icon(
            LucideIcons.arrowUpRight,
            size: WsMetrics.iconSm,
            color: ws.text,
          ),
      ],
    );
    if (open == null) return Tooltip(message: url, child: content);
    return ChromeButton(
      label: shown,
      tooltip: url,
      onPressed: open,
      builder: (_, _, focused) => FocusRing(
        shown: focused,
        shape: const RoundedRectangleBorder(
          borderRadius: BorderRadius.all(Radius.circular(WsMetrics.radius)),
        ),
        child: content,
      ),
    );
  }
}
