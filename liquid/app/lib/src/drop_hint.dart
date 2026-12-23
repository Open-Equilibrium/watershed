import 'package:flutter/material.dart';

import 'theme/theme.dart';
import 'theme/tokens.g.dart';

class const DropHint({
  super.key,
  required final IconData icon,
  required final String text,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return IgnorePointer(
      child: Container(
        margin: const .all(WsMetrics.space2),
        decoration: roundedBox(ws.card, border: ws.accent),
        child: Column(
          mainAxisAlignment: .center,
          spacing: WsMetrics.space3,
          children: [
            Icon(icon, size: WsMetrics.iconMd, color: ws.textMuted),
            Text(text, textAlign: .center),
          ],
        ),
      ),
    );
  }
}
