import 'package:flutter/material.dart';

import 'controls.dart';
import 'theme/icons.dart';
import 'theme/theme.dart';
import 'theme/tokens.g.dart';

class const LinkAddress({
  super.key,
  required final String url,
  required final VoidCallback? onOpen,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final host = Uri.tryParse(url)?.host ?? '';
    final shown = host.isEmpty ? url : host;
    final open = onOpen;
    final content = Row(
      mainAxisSize: .min,
      children: [
        Flexible(
          child: Text(
            shown,
            style: uiStyle(
              ws.text,
              WsMetrics.fwMedium,
            ).copyWith(decoration: open == null ? .none : .underline),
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
          borderRadius: .all(.circular(WsMetrics.radius)),
        ),
        child: content,
      ),
    );
  }
}
